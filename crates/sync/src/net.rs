//! Sessions over real connections: iroh QUIC, ALPN `jrnl/1`, one stream per
//! journal (SPEC §14.1). Each message is a frame from `wire`.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr};
use tokio::time::timeout;

use crate::session::{Local, Nodes, Session, SessionError};
use crate::wire::{Message, WireError, decode_message, encode_frame, frame_len};

/// The protocol name both ends must agree on (SPEC §14.1).
pub const ALPN: &[u8] = b"jrnl/1";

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

/// Sync one journal with one peer, once, and hang up.
pub async fn sync_with(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    local: &Shared,
) -> Result<Ending, NetError> {
    let connection = endpoint
        .connect(peer, ALPN)
        .await
        .map_err(|e| NetError::Connect(e.to_string()))?;
    let nodes = nodes_of(endpoint, &connection);
    let (mut send, mut recv) = connection
        .open_bi()
        .await
        .map_err(|e| NetError::Stream(e.to_string()))?;
    let journal = lock(local)?.store.id();
    let (mut session, first) = Session::open(journal, nodes);
    write(&mut send, &first).await?;
    let ending = pump(&mut session, local, &mut send, &mut recv).await;
    if ending.is_ok() {
        // Best effort: the peer may already have hung up.
        let _ = write(&mut send, &[Message::Bye]).await;
    }
    let _ = send.finish();
    connection.close(0u32.into(), b"bye");
    ending
}

/// Answers peers that connect with ALPN `jrnl/1`. Give it to an iroh
/// `Router`. Each stream a peer opens is one session.
#[derive(Clone)]
pub struct SyncProtocol {
    endpoint: Endpoint,
    local: Shared,
}

impl SyncProtocol {
    pub fn new(endpoint: Endpoint, local: Shared) -> SyncProtocol {
        SyncProtocol { endpoint, local }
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
        while let Ok((send, recv)) = connection.accept_bi().await {
            tokio::spawn(answer(nodes, self.local.clone(), send, recv));
        }
        Ok(())
    }
}

/// One answering session on one stream.
async fn answer(nodes: Nodes, local: Shared, mut send: SendStream, mut recv: RecvStream) {
    let mut session = Session::answer(nodes);
    let _ = pump(&mut session, &local, &mut send, &mut recv).await;
    let _ = send.finish();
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

fn lock(local: &Shared) -> Result<std::sync::MutexGuard<'_, Local>, NetError> {
    local.lock().map_err(|_| NetError::Poisoned)
}

/// Both node IDs, as the connection proved them.
fn nodes_of(endpoint: &Endpoint, connection: &Connection) -> Nodes {
    Nodes {
        ours: *endpoint.id().as_bytes(),
        theirs: *connection.remote_id().as_bytes(),
    }
}

/// One message, or None if the peer ended the stream cleanly. The length
/// is checked before the rest is read (SPEC §14.9).
async fn read(recv: &mut RecvStream) -> Result<Option<Message>, NetError> {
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

async fn write(send: &mut SendStream, messages: &[Message]) -> Result<(), NetError> {
    for message in messages {
        let frame = encode_frame(message).map_err(NetError::Wire)?;
        send.write_all(&frame)
            .await
            .map_err(|e| NetError::Stream(e.to_string()))?;
    }
    Ok(())
}
