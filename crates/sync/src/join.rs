//! Fetching the start of a journal we are joining over the network (SPEC
//! §6.6): its genesis, which checks itself (its hash is the journal ID), and
//! its founder's identity log. That is enough to start our copy; a normal
//! sync brings the rest. For a private journal we log in first, carrying
//! our admit if we have one.

use iroh::endpoint::{RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr};
use journal_core::journal::{JournalFacts, ParentKind, read_journal_facts};
use journal_core::{Id, SignedEnvelope, open_envelope};

use crate::history::{History, fetch_history};
use crate::snapshot_fetch::fetch_snapshot;

use crate::net::{ALPN, NetError, nodes_of, read, write};
use crate::session::{
    MAX_LOG_ENTRIES, Me, Nodes, belongs_to, make_auth, new_nonce, signed_our_nonce,
};
use crate::wire::{Message, NONCE_LEN, Part, VERSIONS};

/// What we log in with: who we are, our log, and our new admit. A fork's
/// members need no admit: they came with the parent (SPEC §7.1).
pub struct JoinLogin {
    pub me: Me,
    pub log: Vec<SignedEnvelope>,
    pub admit: Option<SignedEnvelope>,
    /// If it is a fork, fetch its inherited history too: we have no copy
    /// of the parent.
    pub needs_history: bool,
    /// A successor's last snapshot part, from the link (SPEC §6.6).
    pub snapshot: Option<Id>,
}

/// The start of a journal. A fork's start also holds its inherited
/// history, since a newcomer has no copy of the parent (SPEC §7.1).
pub struct Start {
    pub genesis: SignedEnvelope,
    pub body: Vec<u8>,
    pub founder_log: Vec<SignedEnvelope>,
    pub history: Option<History>,
    /// A successor's snapshot parts, first to last. Empty for others.
    pub snapshot: Vec<SignedEnvelope>,
}

pub async fn fetch_start(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    journal: Id,
    login: &JoinLogin,
) -> Result<Start, NetError> {
    let connection = endpoint
        .connect(peer, ALPN)
        .await
        .map_err(|e| NetError::Connect(e.to_string()))?;
    let nodes = nodes_of(endpoint, &connection);
    let (mut send, mut recv) = connection
        .open_bi()
        .await
        .map_err(|e| NetError::Stream(e.to_string()))?;
    let hello = Message::Hello {
        versions: VERSIONS.to_vec(),
    };
    write(&mut send, &[hello, Message::Subscribe { journal }]).await?;
    let start = fetch(&mut send, &mut recv, nodes, journal, login).await;
    let _ = write(&mut send, &[Message::Bye]).await;
    let _ = send.finish();
    connection.close(0u32.into(), b"bye");
    start
}

async fn fetch(
    send: &mut SendStream,
    recv: &mut RecvStream,
    nodes: Nodes,
    journal: Id,
    login: &JoinLogin,
) -> Result<Start, NetError> {
    subscribe(send, recv, nodes, journal, login).await?;
    let want = |part| Message::Want {
        part,
        ids: vec![journal],
    };
    write(send, &[want(Part::Envelope), want(Part::Body)]).await?;
    let (genesis, body) = genesis_and_body(recv, journal).await?;
    let founder = genesis
        .envelope
        .author
        .ok_or(NetError::BadStart("no founder"))?;
    write(
        send,
        &[Message::WantLog {
            identities: vec![founder],
        }],
    )
    .await?;
    let founder_log = founder_log(recv, founder).await?;
    let kind = match read_journal_facts(&genesis.envelope) {
        Ok(JournalFacts::Genesis {
            parent: Some(parent),
            ..
        }) => Some((parent.kind, parent.split)),
        _ => None,
    };
    let mut start = Start {
        genesis,
        body,
        founder_log,
        history: None,
        snapshot: Vec::new(),
    };
    match kind {
        Some((ParentKind::Fork, split)) if login.needs_history => {
            start.history = Some(fetch_history(send, recv, &split).await?);
        }
        Some((ParentKind::Successor, _)) => {
            let last = login
                .snapshot
                .ok_or(NetError::BadStart("the link names no snapshot"))?;
            start.snapshot = fetch_snapshot(send, recv, &start.genesis, last).await?;
        }
        _ => {}
    }
    Ok(start)
}

/// Until SUBSCRIBED. A private journal asks us to log in first. Their own
/// answer we can only check for its signature: we can't yet tell whether
/// they are a member, but we have nothing to leak (SPEC §6.6).
async fn subscribe(
    send: &mut SendStream,
    recv: &mut RecvStream,
    nodes: Nodes,
    journal: Id,
    login: &JoinLogin,
) -> Result<(), NetError> {
    let mut our_nonce: Option<[u8; NONCE_LEN]> = None;
    let mut they_answered = false;
    loop {
        let message = read(recv).await?.ok_or(NetError::Refused)?;
        match message {
            // Log heads are for a full sync; a join reads what it needs.
            Message::Hello { .. } | Message::Peers { .. } | Message::LogHeads { .. } => {}
            Message::Challenge { nonce } if our_nonce.is_none() => {
                let mine = new_nonce().map_err(NetError::Session)?;
                let admit = login.admit.as_ref().map(|a| a.to_bytes());
                let auth = make_auth(
                    &journal,
                    &nodes,
                    (&nonce, &mine),
                    &login.me,
                    &login.log,
                    admit,
                );
                write(send, &[auth]).await?;
                our_nonce = Some(mine);
            }
            Message::Auth {
                nonce, device, sig, ..
            } => {
                let Some(mine) = our_nonce else {
                    return Err(NetError::BadStart("an answer we never asked for"));
                };
                if !signed_our_nonce(&journal, &nodes, &mine, &nonce, &device, &sig) {
                    return Err(NetError::BadStart("a forged login answer"));
                }
                they_answered = true;
            }
            Message::Subscribed if our_nonce.is_none() || they_answered => return Ok(()),
            Message::NoJournal | Message::Bye => return Err(NetError::Refused),
            _ => return Err(NetError::BadStart("a message out of order")),
        }
    }
}

async fn genesis_and_body(
    recv: &mut RecvStream,
    journal: Id,
) -> Result<(SignedEnvelope, Vec<u8>), NetError> {
    let mut genesis: Option<SignedEnvelope> = None;
    let mut bodies: Vec<Vec<u8>> = Vec::new();
    loop {
        if let Some(found) = &genesis {
            let hash = found
                .envelope
                .body_hash
                .ok_or(NetError::BadStart("a genesis with no body"))?;
            if let Some(body) = bodies.iter().find(|b| Id::hash_of(b) == hash) {
                return Ok((found.clone(), body.clone()));
            }
        }
        let message = read(recv).await?.ok_or(NetError::Refused)?;
        match message {
            Message::Peers { .. } | Message::LogHeads { .. } => {}
            Message::Entries { envelopes } => {
                for bytes in envelopes {
                    let entry =
                        open_envelope(&bytes).map_err(|_| NetError::BadStart("a forged entry"))?;
                    let is_it =
                        entry.id == journal && entry.envelope.entry_type == "journal.genesis";
                    if !is_it {
                        return Err(NetError::BadStart("not the journal's genesis"));
                    }
                    genesis = Some(entry);
                }
            }
            Message::Bodies { bodies: more } => bodies.extend(more),
            Message::Gone { .. } => return Err(NetError::BadStart("they lack the genesis")),
            _ => return Err(NetError::BadStart("a message out of order")),
        }
        if bodies.len() > 2 {
            return Err(NetError::BadStart("bodies we never asked for"));
        }
    }
}

async fn founder_log(recv: &mut RecvStream, founder: Id) -> Result<Vec<SignedEnvelope>, NetError> {
    loop {
        let message = read(recv).await?.ok_or(NetError::Refused)?;
        match message {
            Message::Peers { .. } | Message::LogHeads { .. } => {}
            // Profile words come later, when log heads are compared (§14.4).
            Message::Log {
                identity,
                entries,
                profile: _,
            } if identity == founder => {
                if entries.len() > MAX_LOG_ENTRIES {
                    return Err(NetError::BadStart("a log that is too long"));
                }
                let mut log = Vec::with_capacity(entries.len());
                for bytes in entries {
                    let entry = open_envelope(&bytes)
                        .map_err(|_| NetError::BadStart("a forged log entry"))?;
                    if !belongs_to(&entry, &founder) {
                        return Err(NetError::BadStart("a log entry from another log"));
                    }
                    log.push(entry);
                }
                return Ok(log);
            }
            Message::Gone { .. } => return Err(NetError::BadStart("they lack the founder's log")),
            _ => return Err(NetError::BadStart("a message out of order")),
        }
    }
}
