//! One journal's sync with one peer (SPEC §14). No networking here: each
//! message in gives the messages to send back, so tests can run two
//! sessions side by side in memory.

use std::fmt;

use journal_core::Id;
use journal_core::journal::Identities;
use journal_store::{IdentityStore, JournalStore, StoreError};

use crate::reconcile::{Initiator, ReconcileError, Responder, Step};
use crate::wire::{MAX_IDS, Message, VERSIONS};

mod fetch;
mod order;
mod serve;

use fetch::Fetch;

/// Everything on our side a session reads and writes.
pub struct Local {
    pub store: JournalStore,
    pub identity_store: IdentityStore,
    /// The identity logs in `identity_store`, read and checked.
    pub identities: Identities,
}

/// Things no honest peer does. Any of them ends the session (SPEC §14.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misbehavior {
    /// A message that makes no sense at this point.
    OutOfOrder,
    /// A bad signature, a hash that doesn't match, or bad encoding.
    Forged,
    /// Something we never asked for.
    Unsolicited,
    /// An identity log entry that isn't part of that log.
    NotInLog,
    LogTooLong,
    /// An entry from some other journal.
    WrongJournal,
    Reconcile(ReconcileError),
    /// More refused entries than an honest peer would ever relay.
    TooManyRefused,
}

#[derive(Debug)]
pub enum SessionError {
    Misbehaved(Misbehavior),
    /// Our own disk or store failed; not the peer's fault.
    Local(StoreError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Misbehaved(what) => write!(f, "the peer misbehaved: {what:?}"),
            SessionError::Local(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<StoreError> for SessionError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::WrongJournal => SessionError::Misbehaved(Misbehavior::WrongJournal),
            other => SessionError::Local(other),
        }
    }
}

impl From<Misbehavior> for SessionError {
    fn from(what: Misbehavior) -> Self {
        SessionError::Misbehaved(what)
    }
}

impl From<ReconcileError> for SessionError {
    fn from(error: ReconcileError) -> Self {
        SessionError::Misbehaved(Misbehavior::Reconcile(error))
    }
}

/// Who started the session. The opener runs the reconciliation.
enum Side {
    Opener { initiator: Option<Initiator> },
    Answerer { responder: Option<Responder> },
}

pub struct Session {
    side: Side,
    got_hello: bool,
    subscribed: bool,
    closed: bool,
    fetch: Fetch,
}

impl Session {
    /// Start syncing a journal with a peer. Send the messages returned.
    pub fn open(journal: Id) -> (Session, Vec<Message>) {
        let session = Session::new(Side::Opener { initiator: None });
        let hello = Message::Hello {
            versions: VERSIONS.to_vec(),
        };
        (session, vec![hello, Message::Subscribe { journal }])
    }

    /// Wait for a peer to start.
    pub fn answer() -> Session {
        Session::new(Side::Answerer { responder: None })
    }

    fn new(side: Side) -> Session {
        Session {
            side,
            got_hello: false,
            subscribed: false,
            closed: false,
            fetch: Fetch::default(),
        }
    }

    /// The session ended, by either side or because the peer misbehaved.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Nothing asked and not yet answered. The session can stay open for
    /// new entries.
    pub fn is_idle(&self) -> bool {
        self.fetch.is_idle()
    }

    /// Take one message from the peer and get the messages to send back.
    /// An error ends the session.
    pub fn handle(
        &mut self,
        message: Message,
        local: &mut Local,
    ) -> Result<Vec<Message>, SessionError> {
        if self.closed {
            return Ok(Vec::new());
        }
        let result = self.dispatch(message, local);
        if result.is_err() {
            self.closed = true;
        }
        result
    }

    fn dispatch(
        &mut self,
        message: Message,
        local: &mut Local,
    ) -> Result<Vec<Message>, SessionError> {
        if !self.got_hello {
            return self.hello(message);
        }
        match message {
            Message::Bye | Message::Unsubscribe | Message::NoJournal => {
                self.closed = true;
                Ok(Vec::new())
            }
            Message::Subscribe { journal } => self.subscribe(journal, local),
            Message::Subscribed => self.subscribed(local),
            _ if !self.subscribed => Err(Misbehavior::OutOfOrder.into()),
            Message::Reconcile { data } => self.reconcile(&data, local),
            Message::Want { part, ids } => Ok(serve::want(part, &ids, local)?),
            Message::WantLog { identities } => Ok(serve::logs(&identities, local)?),
            Message::Entries { envelopes } => {
                self.fetch.take_entries(&envelopes, local)?;
                self.fetch.next_wants(local)
            }
            Message::Bodies { bodies } => {
                self.fetch.take_bodies(&bodies, local)?;
                self.fetch.next_wants(local)
            }
            Message::Log { identity, entries } => {
                self.fetch.take_log(identity, &entries, local)?;
                self.fetch.next_wants(local)
            }
            Message::Gone { ids } => {
                self.fetch.take_gone(&ids)?;
                self.fetch.next_wants(local)
            }
            Message::Announce { ids } => {
                self.fetch.queue_envelopes(&ids);
                self.fetch.next_wants(local)
            }
            // Peer exchange and proofs come in later pieces.
            Message::Peers { .. } | Message::Proof { .. } => Ok(Vec::new()),
            Message::Hello { .. } => Err(Misbehavior::OutOfOrder.into()),
        }
    }

    /// The first message must be a hello we can speak.
    fn hello(&mut self, message: Message) -> Result<Vec<Message>, SessionError> {
        let Message::Hello { versions } = message else {
            return Err(Misbehavior::OutOfOrder.into());
        };
        self.got_hello = true;
        if !versions.iter().any(|v| VERSIONS.contains(v)) {
            self.closed = true;
            return Ok(vec![Message::Bye]);
        }
        match self.side {
            Side::Answerer { .. } => Ok(vec![Message::Hello {
                versions: VERSIONS.to_vec(),
            }]),
            Side::Opener { .. } => Ok(Vec::new()),
        }
    }

    fn subscribe(&mut self, journal: Id, local: &Local) -> Result<Vec<Message>, SessionError> {
        let Side::Answerer { responder } = &mut self.side else {
            return Err(Misbehavior::OutOfOrder.into());
        };
        if self.subscribed {
            return Err(Misbehavior::OutOfOrder.into());
        }
        // Private journals wait for the membership check (SPEC §14.7).
        if journal != local.store.id() || local.store.is_private() {
            self.closed = true;
            return Ok(vec![Message::NoJournal]);
        }
        *responder = Some(Responder::new(&local.store.sync_items())?);
        self.subscribed = true;
        Ok(vec![Message::Subscribed])
    }

    fn subscribed(&mut self, local: &Local) -> Result<Vec<Message>, SessionError> {
        let Side::Opener { initiator } = &mut self.side else {
            return Err(Misbehavior::OutOfOrder.into());
        };
        if self.subscribed {
            return Err(Misbehavior::OutOfOrder.into());
        }
        self.subscribed = true;
        let (started, first) = Initiator::start(&local.store.sync_items())?;
        *initiator = Some(started);
        Ok(vec![Message::Reconcile { data: first }])
    }

    fn reconcile(&mut self, data: &[u8], local: &mut Local) -> Result<Vec<Message>, SessionError> {
        match &mut self.side {
            Side::Answerer { responder } => {
                let responder = responder.as_mut().ok_or(Misbehavior::OutOfOrder)?;
                Ok(vec![Message::Reconcile {
                    data: responder.answer(data)?,
                }])
            }
            Side::Opener { initiator } => {
                let running = initiator.as_mut().ok_or(Misbehavior::OutOfOrder)?;
                if let Step::Send(next) = running.step(data)? {
                    return Ok(vec![Message::Reconcile { data: next }]);
                }
                let (need, have) = (running.need()?, running.have()?);
                *initiator = None;
                // What only we have, the peer may ask for.
                let mut out: Vec<Message> = have
                    .chunks(MAX_IDS)
                    .map(|ids| Message::Announce { ids: ids.to_vec() })
                    .collect();
                self.fetch.queue_envelopes(&need);
                out.extend(self.fetch.next_wants(local)?);
                Ok(out)
            }
        }
    }
}
