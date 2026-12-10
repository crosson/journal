//! One journal's sync with one peer (SPEC §14). No networking here: each
//! message in gives the messages to send back, so tests can run two
//! sessions side by side in memory.

use std::fmt;

use journal_core::Id;
use journal_core::journal::Identities;
use journal_store::{IdentityStore, JournalStore, StoreError};

use crate::activity::Activity;
use crate::peers::KnownPeers;
use crate::reconcile::{Initiator, ReconcileError, Responder, Step};
use crate::wire::{MAX_IDS, MAX_PEERS, Message, NODE_ID_LEN, VERSIONS};

mod fetch;
mod login;
mod order;
mod private;
mod serve;

use fetch::Fetch;
pub(crate) use fetch::{MAX_LOG_ENTRIES, belongs_to};
pub use login::{Me, make_auth, new_nonce, signed_our_nonce};
use private::Login;

/// The iroh node IDs at both ends of the connection, which it proves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nodes {
    pub ours: [u8; NODE_ID_LEN],
    pub theirs: [u8; NODE_ID_LEN],
}

/// Everything on our side a session reads and writes.
pub struct Local {
    pub store: JournalStore,
    pub identity_store: IdentityStore,
    /// The identity logs in `identity_store`, read and checked.
    pub identities: Identities,
    /// Who we are, for private journals. None: we can't log in to any.
    pub me: Option<Me>,
    /// Peers we know for this journal.
    pub peers: KnownPeers,
    pub activity: Activity,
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
    /// A login carried an admit that isn't theirs or doesn't pass.
    BadAdmit,
    /// A proof whose body is fine after all.
    FalseProof,
    TooManyProofs,
}

#[derive(Debug)]
pub enum SessionError {
    Misbehaved(Misbehavior),
    /// Our own disk or store failed; not the peer's fault.
    Local(StoreError),
    /// We couldn't get random bytes for a login nonce.
    NoRandomness,
    /// The journal won't take their admit, say its invite was revoked.
    AdmitRefused,
    /// A body that breaks the rules came plainly, not as a proof (SPEC
    /// §9.7). We keep the proof and stop, but it's no strike.
    PlainBadBody,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Misbehaved(what) => write!(f, "the peer misbehaved: {what:?}"),
            SessionError::Local(error) => write!(f, "{error}"),
            SessionError::NoRandomness => write!(f, "no random bytes for a login"),
            SessionError::AdmitRefused => write!(f, "the journal won't take this invite"),
            SessionError::PlainBadBody => write!(f, "the peer sent a broken body"),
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
    nodes: Nodes,
    login: Login,
    got_hello: bool,
    subscribed: bool,
    closed: bool,
    fetch: Fetch,
    /// We said DONE, and they did (see `Message::Done`).
    told_done: bool,
    heard_done: bool,
    /// Opener: once reconciled, did the peer lack an entry we placed?
    they_lacked: Option<bool>,
}

impl Session {
    /// Start syncing a journal with a peer. Send the messages returned.
    pub fn open(journal: Id, nodes: Nodes) -> (Session, Vec<Message>) {
        let session = Session::new(Side::Opener { initiator: None }, nodes);
        let hello = Message::Hello {
            versions: VERSIONS.to_vec(),
        };
        (session, vec![hello, Message::Subscribe { journal }])
    }

    /// Wait for a peer to start.
    pub fn answer(nodes: Nodes) -> Session {
        Session::new(Side::Answerer { responder: None }, nodes)
    }

    fn new(side: Side, nodes: Nodes) -> Session {
        Session {
            side,
            nodes,
            login: Login::NotYet,
            got_hello: false,
            subscribed: false,
            closed: false,
            fetch: Fetch::default(),
            told_done: false,
            heard_done: false,
            they_lacked: None,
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

    /// Opener only: both sides have everything the other offered, so a
    /// one-shot sync can say BYE.
    pub fn is_finished(&self) -> bool {
        matches!(self.side, Side::Opener { .. }) && self.caught_up()
    }

    /// Opener: was the peer up to date, lacking none of the entries we
    /// placed? Our waiting ones don't count: peers may rightly drop or
    /// refuse those. None until reconciling ends. It scores the peer (SPEC §14.2, re-sync).
    pub fn peer_was_current(&self) -> Option<bool> {
        self.they_lacked.map(|lacked| !lacked)
    }

    /// The node on the other end.
    pub fn their_node(&self) -> crate::live::Peer {
        self.nodes.theirs
    }

    /// Both sides have everything the other offered, on either side.
    pub fn caught_up(&self) -> bool {
        self.told_done && self.heard_done && self.fetch.is_idle()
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
        let result = self
            .dispatch(message, local)
            .and_then(|out| self.fetch.check_plain_bodies(local).map(|()| out));
        match result {
            Ok(mut out) => {
                out.extend(self.answer_done());
                Ok(out)
            }
            Err(error) => {
                self.closed = true;
                Err(error)
            }
        }
    }

    /// Answerer: once the opener said DONE and we have nothing left to ask,
    /// say DONE back.
    fn answer_done(&mut self) -> Option<Message> {
        let answering = matches!(self.side, Side::Answerer { .. });
        if answering && self.heard_done && !self.told_done && self.fetch.is_idle() && !self.closed {
            self.told_done = true;
            return Some(Message::Done);
        }
        None
    }

    fn heard_done(&mut self) -> Result<Vec<Message>, SessionError> {
        // The opener speaks first; each side says it once.
        let opener_first = matches!(self.side, Side::Answerer { .. }) || self.told_done;
        if self.heard_done || !opener_first {
            return Err(Misbehavior::OutOfOrder.into());
        }
        self.heard_done = true;
        Ok(Vec::new())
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
            Message::Challenge { nonce } => self.challenged(&nonce, local),
            Message::Auth {
                nonce,
                device,
                sig,
                identity,
                log,
                admit,
            } => {
                let auth = login::Auth {
                    nonce: &nonce,
                    device: &device,
                    sig: &sig,
                    identity: &identity,
                    log: &log,
                    admit: admit.as_deref(),
                };
                self.authed(&auth, local)
            }
            _ if !self.subscribed => Err(Misbehavior::OutOfOrder.into()),
            _ if !self.still_allowed(local) => Ok(self.shut_out()),
            Message::Reconcile { data } => self.reconcile(&data, local),
            Message::Want { part, ids } => Ok(serve::want(part, &ids, local)?),
            Message::WantLog { identities } => Ok(serve::logs(&identities, local)?),
            Message::Entries { envelopes } => {
                self.fetch.take_entries(&envelopes, local)?;
                if !self.still_allowed(local) {
                    return Ok(self.shut_out());
                }
                self.fetch.next_wants(local)
            }
            Message::Bodies { bodies } => {
                self.fetch.take_bodies(&bodies, local)?;
                self.fetch.next_wants(local)
            }
            Message::Log {
                identity,
                entries,
                profile,
            } => {
                self.fetch
                    .take_log(identity, &entries, profile.as_deref(), local)?;
                if !self.still_allowed(local) {
                    return Ok(self.shut_out());
                }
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
            Message::Peers { nodes } => Ok(self.heard_peers(&nodes, local)),
            Message::LogHeads { heads } => {
                self.fetch.take_heads(&heads, local)?;
                self.fetch.next_wants(local)
            }
            Message::Proof { envelope, body } => {
                self.fetch.take_proof(&envelope, &body, local)?;
                self.fetch.next_wants(local)
            }
            Message::Done => self.heard_done(),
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

    fn subscribe(&mut self, journal: Id, local: &mut Local) -> Result<Vec<Message>, SessionError> {
        let asked_before = !matches!(self.login, Login::NotYet);
        if self.subscribed || asked_before || !matches!(self.side, Side::Answerer { .. }) {
            return Err(Misbehavior::OutOfOrder.into());
        }
        if journal != local.store.id() {
            self.closed = true;
            return Ok(vec![Message::NoJournal]);
        }
        if local.store.is_private() {
            return self.challenge(local);
        }
        self.accept(local)
    }

    /// Let the peer in: start answering its reconciliation, and share peers.
    fn accept(&mut self, local: &mut Local) -> Result<Vec<Message>, SessionError> {
        let Side::Answerer { responder } = &mut self.side else {
            return Err(Misbehavior::OutOfOrder.into());
        };
        *responder = Some(Responder::ready(local.store.sync_items())?);
        self.subscribed = true;
        let mut out = vec![Message::Subscribed, self.share_peers(local)];
        out.extend(serve::log_heads(local)?);
        Ok(out)
    }

    /// Now that we sync with them, remember them, and tell them who else
    /// we know for this journal (SPEC §14.2). Never their own ID, or ours.
    fn share_peers(&self, local: &mut Local) -> Message {
        local.peers.add(self.nodes.theirs, None);
        let nodes = local
            .peers
            .ids()
            .into_iter()
            .filter(|id| *id != self.nodes.theirs && *id != self.nodes.ours)
            .take(MAX_PEERS)
            .collect();
        Message::Peers { nodes }
    }

    /// Peers they told us about, within our limits.
    fn heard_peers(&self, nodes: &[[u8; NODE_ID_LEN]], local: &mut Local) -> Vec<Message> {
        for id in nodes {
            if *id != self.nodes.ours {
                local.peers.add(*id, None);
            }
        }
        Vec::new()
    }

    fn subscribed(&mut self, local: &mut Local) -> Result<Vec<Message>, SessionError> {
        let Side::Opener { initiator } = &mut self.side else {
            return Err(Misbehavior::OutOfOrder.into());
        };
        // A private journal's peer must have logged in first (SPEC §14.7).
        let logged_in = matches!(self.login, Login::Member { .. });
        if self.subscribed || (local.store.is_private() && !logged_in) {
            return Err(Misbehavior::OutOfOrder.into());
        }
        self.subscribed = true;
        let (started, first) = Initiator::start_ready(local.store.sync_items())?;
        *initiator = Some(started);
        let mut out = vec![Message::Reconcile { data: first }, self.share_peers(local)];
        out.extend(serve::log_heads(local)?);
        Ok(out)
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
                self.they_lacked = Some(have.iter().any(|id| is_placed(local, id)));
                // What only we have, the peer may ask for.
                let mut out: Vec<Message> = have
                    .chunks(MAX_IDS)
                    .map(|ids| Message::Announce { ids: ids.to_vec() })
                    .collect();
                self.fetch.queue_envelopes(&need);
                out.extend(self.fetch.next_wants(local)?);
                // That is all we have to offer.
                out.push(Message::Done);
                self.told_done = true;
                Ok(out)
            }
        }
    }
}

/// Accepted, or kept as a void link.
fn is_placed(local: &Local, id: &Id) -> bool {
    let state = local.store.state();
    state.accepted.contains_key(id) || state.links.contains_key(id)
}
