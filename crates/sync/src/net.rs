//! Sessions over real connections: iroh QUIC, ALPN `jrnl/1`, one stream per
//! journal (SPEC §14.1). Each message is a frame from `wire`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr};
use journal_core::Id;
use tokio::time::timeout;

use crate::blocks::Blocks;
use crate::gate::{Full, Gate};
use crate::session::{Local, Nodes, Session, SessionError};
use crate::wire::{Message, VERSIONS, WireError, decode_message, encode_frame, frame_len};

/// The protocol name both ends must agree on (SPEC §14.1).
pub const ALPN: &[u8] = b"jrnl/1";

/// Why we close a connection to a node we blocked.
const BLOCKED: &[u8] = b"blocked";

/// A peer that goes quiet this long is dropped.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// One journal's local side, shared by every session that syncs it.
pub type Shared = Arc<Mutex<Local>>;

#[derive(Debug)]
pub enum NetError {
    Connect(String),
    /// Reading or writing the stream failed, or it ended too soon.
    Stream(String),
    TimedOut,
    Wire(WireError),
    Session(SessionError),
    /// Another session panicked while holding our journal.
    Poisoned,
    /// The peer won't share this journal with us.
    Refused,
    /// While joining, the peer sent something wrong.
    BadStart(&'static str),
    /// The peer closed the connection because it blocked us.
    BlockedUs,
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Connect(why) => write!(f, "could not connect: {why}"),
            NetError::Stream(why) => write!(f, "connection failed: {why}"),
            NetError::TimedOut => write!(f, "the peer went quiet"),
            NetError::Wire(error) => write!(f, "{error}"),
            NetError::Session(error) => write!(f, "{error}"),
            NetError::Poisoned => write!(f, "the journal is not usable after an earlier crash"),
            NetError::Refused => write!(f, "the peer won't share this journal with us"),
            NetError::BadStart(what) => write!(f, "the peer sent a bad start: {what}"),
            NetError::BlockedUs => write!(f, "the peer blocked us for now"),
        }
    }
}

impl std::error::Error for NetError {}

/// How a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// Both sides had everything the other offered.
    Finished,
    /// The peer said bye, or doesn't share this journal with us.
    Closed,
}

/// What one sync we started found.
#[derive(Debug)]
pub struct Synced {
    pub result: Result<Ending, NetError>,
    /// Did the peer lack nothing we had? None if we never got that far.
    /// Known even if the sync failed later, say while fetching bodies.
    pub peer_was_current: Option<bool>,
}

/// Sync one journal with one peer, once, and hang up.
pub async fn sync_with(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    local: &Shared,
) -> Result<Ending, NetError> {
    sync_scored(endpoint, peer, local).await.result
}

/// `sync_with`, also saying whether the peer was up to date.
pub async fn sync_scored(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    local: &Shared,
) -> Synced {
    let connection = match endpoint.connect(peer, ALPN).await {
        Ok(connection) => connection,
        Err(e) => {
            return Synced {
                result: Err(NetError::Connect(e.to_string())),
                peer_was_current: None,
            };
        }
    };
    let (result, peer_was_current) = talk(endpoint, &connection, local).await;
    let result = match result {
        // A peer that broke the rules can't hide it by saying it blocked us.
        Err(_) if !misbehaved(&result) && closed_as_blocked(&connection) => {
            Err(NetError::BlockedUs)
        }
        other => other,
    };
    connection.close(0u32.into(), b"bye");
    Synced {
        result,
        peer_was_current,
    }
}

/// Run one session; also say whether the peer was up to date, if we got
/// that far.
async fn talk(
    endpoint: &Endpoint,
    connection: &Connection,
    local: &Shared,
) -> (Result<Ending, NetError>, Option<bool>) {
    let nodes = nodes_of(endpoint, connection);
    let (mut send, mut recv) = match connection.open_bi().await {
        Ok(streams) => streams,
        Err(e) => return (Err(NetError::Stream(e.to_string())), None),
    };
    let journal = match lock(local) {
        Ok(local) => local.store.id(),
        Err(e) => return (Err(e), None),
    };
    let (mut session, first) = Session::open(journal, nodes);
    if let Err(e) = write(&mut send, &first).await {
        return (Err(e), None);
    }
    let ending = counted(&mut session, local, &mut send, &mut recv).await;
    if ending.is_ok() {
        // Best effort: the peer may already have hung up.
        let _ = write(&mut send, &[Message::Bye]).await;
    }
    let _ = send.finish();
    (ending, session.peer_was_current())
}

/// Did the peer close the connection because it blocked us?
fn closed_as_blocked(connection: &Connection) -> bool {
    match connection.close_reason() {
        Some(ConnectionError::ApplicationClosed(close)) => close.reason.as_ref() == BLOCKED,
        _ => false,
    }
}

/// Answers peers that connect with ALPN `jrnl/1`. Give it to an iroh
/// `Router`. Each stream a peer opens is one session.
#[derive(Clone)]
pub struct SyncProtocol {
    endpoint: Endpoint,
    journals: Journals,
    gate: Gate,
    blocks: Blocks,
}

impl SyncProtocol {
    /// `blocks` is the node's one block list, shared with its live syncs.
    pub fn new(endpoint: Endpoint, journals: Journals, blocks: Blocks) -> SyncProtocol {
        SyncProtocol::with_gate(endpoint, journals, blocks, Gate::default())
    }

    /// The same, with our own limits on sessions.
    pub fn with_gate(
        endpoint: Endpoint,
        journals: Journals,
        blocks: Blocks,
        gate: Gate,
    ) -> SyncProtocol {
        SyncProtocol {
            endpoint,
            journals,
            gate,
            blocks,
        }
    }
}

/// The journals a node serves, by ID. Cheap to clone; all clones share.
#[derive(Clone, Default)]
pub struct Journals(Arc<Mutex<BTreeMap<Id, Shared>>>);

impl Journals {
    pub fn new() -> Journals {
        Journals::default()
    }

    /// Serve just this one journal.
    pub fn one(local: Shared) -> Result<Journals, NetError> {
        let journals = Journals::new();
        journals.add(local)?;
        Ok(journals)
    }

    pub fn add(&self, local: Shared) -> Result<(), NetError> {
        let id = lock(&local)?.store.id();
        lock(&self.0)?.insert(id, local);
        Ok(())
    }

    /// Stop answering for this journal.
    pub fn remove(&self, journal: &Id) -> Result<(), NetError> {
        lock(&self.0)?.remove(journal);
        Ok(())
    }

    pub fn get(&self, journal: &Id) -> Option<Shared> {
        self.0.lock().ok()?.get(journal).cloned()
    }
}

impl fmt::Debug for SyncProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SyncProtocol")
    }
}

impl ProtocolHandler for SyncProtocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let nodes = nodes_of(&self.endpoint, &connection);
        let blocked = || self.blocks.is_blocked(&nodes.theirs, Instant::now());
        while !blocked() {
            let Ok((send, recv)) = connection.accept_bi().await else {
                return Ok(());
            };
            // They may have been blocked while we waited.
            if blocked() {
                break;
            }
            // Full: drop the stream unanswered. An honest peer tries later.
            let pass = match self.gate.enter(nodes.theirs) {
                Ok(pass) => pass,
                Err(Full::ThisNode) => {
                    self.blocks.flooded(nodes.theirs, Instant::now());
                    continue;
                }
                Err(Full::Everyone) => continue,
            };
            let journals = self.journals.clone();
            let blocks = self.blocks.clone();
            tokio::spawn(async move {
                if answer(nodes, journals, send, recv).await {
                    blocks.misbehaved(nodes.theirs, Instant::now());
                }
                drop(pass);
            });
        }
        connection.close(0u32.into(), BLOCKED);
        Ok(())
    }
}

/// One answering session on one stream. Its first two messages say which
/// journal it is for. True if the peer misbehaved.
async fn answer(
    nodes: Nodes,
    journals: Journals,
    mut send: SendStream,
    mut recv: RecvStream,
) -> bool {
    let result = answer_stream(nodes, &journals, &mut send, &mut recv).await;
    let _ = send.finish();
    misbehaved(&result)
}

/// Did the session end because the peer broke the rules? Timeouts and lost
/// connections don't count: those happen to honest peers too.
pub(crate) fn misbehaved<T>(result: &Result<T, NetError>) -> bool {
    match result {
        // We could not build our own message: our fault, not theirs.
        Err(NetError::Wire(WireError::CantSend)) => false,
        Err(NetError::Wire(_) | NetError::Session(SessionError::Misbehaved(_))) => true,
        _ => false,
    }
}

async fn answer_stream(
    nodes: Nodes,
    journals: &Journals,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> Result<Ending, NetError> {
    let (Some(hello), Some(subscribe)) = (read(recv).await?, read(recv).await?) else {
        return Ok(Ending::Closed);
    };
    let Message::Subscribe { journal } = &subscribe else {
        return Ok(Ending::Closed);
    };
    let Some(local) = journals.get(journal) else {
        let hello_back = Message::Hello {
            versions: VERSIONS.to_vec(),
        };
        write(send, &[hello_back, Message::NoJournal]).await?;
        return Ok(Ending::Closed);
    };
    let mut session = Session::answer(nodes);
    let replies = {
        let mut held = lock(&local)?;
        let mut replies = session
            .handle(hello, &mut held)
            .map_err(NetError::Session)?;
        replies.extend(
            session
                .handle(subscribe, &mut held)
                .map_err(NetError::Session)?,
        );
        replies
    };
    write(send, &replies).await?;
    counted(&mut session, &local, send, recv).await
}

/// Run the session, noting it in the journal's activity for the app. The
/// opener hangs up right after BYE, so the answerer may see an error even
/// when both sides caught up.
async fn counted(
    session: &mut Session,
    local: &Shared,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> Result<Ending, NetError> {
    let before = {
        let mut held = lock(local)?;
        held.activity.began();
        held.store.placed().len()
    };
    let ending = pump(session, local, send, recv).await;
    if let Ok(mut held) = local.lock() {
        let worked = ending.is_ok() || session.caught_up();
        held.activity.ended(worked, Instant::now());
        if worked {
            let new_entries = held.store.placed().len().saturating_sub(before);
            held.activity.record(session.their_node(), new_entries);
        }
    }
    ending
}

/// Read, handle, reply, until the session ends.
async fn pump(
    session: &mut Session,
    local: &Shared,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> Result<Ending, NetError> {
    loop {
        if session.is_finished() {
            return Ok(Ending::Finished);
        }
        if session.is_closed() {
            return Ok(Ending::Closed);
        }
        let Some(message) = read(recv).await? else {
            return Ok(Ending::Closed);
        };
        let replies = {
            let mut local = lock(local)?;
            session.handle(message, &mut local)
        };
        let replies = replies.map_err(NetError::Session)?;
        write(send, &replies).await?;
    }
}

fn lock<T>(shared: &Mutex<T>) -> Result<std::sync::MutexGuard<'_, T>, NetError> {
    shared.lock().map_err(|_| NetError::Poisoned)
}

/// Both node IDs, as the connection proved them.
pub(crate) fn nodes_of(endpoint: &Endpoint, connection: &Connection) -> Nodes {
    Nodes {
        ours: *endpoint.id().as_bytes(),
        theirs: *connection.remote_id().as_bytes(),
    }
}

/// One message, or None if the peer ended the stream cleanly. The length
/// is checked before the rest is read (SPEC §14.9).
pub(crate) async fn read(recv: &mut RecvStream) -> Result<Option<Message>, NetError> {
    let mut prefix = [0u8; 4];
    match timeout(READ_TIMEOUT, recv.read_exact(&mut prefix)).await {
        Err(_) => return Err(NetError::TimedOut),
        Ok(Err(iroh::endpoint::ReadExactError::FinishedEarly(0))) => return Ok(None),
        Ok(Err(e)) => return Err(NetError::Stream(e.to_string())),
        Ok(Ok(())) => {}
    }
    let len = frame_len(prefix).map_err(NetError::Wire)?;
    let mut body = vec![0u8; len];
    match timeout(READ_TIMEOUT, recv.read_exact(&mut body)).await {
        Err(_) => return Err(NetError::TimedOut),
        Ok(Err(e)) => return Err(NetError::Stream(e.to_string())),
        Ok(Ok(())) => {}
    }
    decode_message(&body).map(Some).map_err(NetError::Wire)
}

pub(crate) async fn write(send: &mut SendStream, messages: &[Message]) -> Result<(), NetError> {
    for message in messages {
        let frame = encode_frame(message).map_err(NetError::Wire)?;
        send.write_all(&frame)
            .await
            .map_err(|e| NetError::Stream(e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Misbehavior;

    fn failed(error: NetError) -> Result<(), NetError> {
        Err(error)
    }

    #[test]
    fn only_the_peer_breaking_rules_is_a_strike() {
        let bad = Misbehavior::BadAdmit;
        assert!(misbehaved(&failed(NetError::Session(
            SessionError::Misbehaved(bad)
        ))));
        assert!(misbehaved(&failed(NetError::Wire(WireError::TooBig))));
        assert!(!misbehaved(&failed(NetError::Session(
            SessionError::AdmitRefused
        ))));
        assert!(!misbehaved(&failed(NetError::Session(
            SessionError::PlainBadBody
        ))));
        assert!(!misbehaved(&failed(NetError::Wire(WireError::CantSend))));
        assert!(!misbehaved(&failed(NetError::TimedOut)));
        assert!(!misbehaved(&failed(NetError::BlockedUs)));
    }
}
