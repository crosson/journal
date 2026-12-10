//! Two peers in memory, and a link between them that carries every
//! message through real wire frames.
#![allow(dead_code)]

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

use journal_core::SignedEnvelope;
use journal_store::{IdentityStore, JournalStore};
use journal_sync::activity::Activity;
use journal_sync::peers::KnownPeers;
use journal_sync::session::{Local, Me, Nodes, Session, SessionError};
use journal_sync::wire::{Message, decode_message, encode_frame};

use crate::common::journal::*;

pub const EVERYONE: [Person; 6] = [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY];

/// A peer holding these entries and their bodies, and these people's logs.
pub fn peer(journal: &Journal, entries: &[SignedEnvelope], logs: &[Person], dir: &Path) -> Local {
    let identity_store = IdentityStore::open(&dir.join("identities")).unwrap();
    for person in logs {
        identity_store.add_many(&person.log()).unwrap();
    }
    let identities = identity_store.load_all().unwrap();
    let genesis = &journal.entries[0];
    let genesis_body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let mut store = JournalStore::create(
        &dir.join("journal"),
        genesis,
        genesis_body,
        &identities,
        &BTreeSet::new(),
    )
    .unwrap();
    let bodies: Vec<Vec<u8>> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect();
    store.add_batch(entries, &bodies, &identities).unwrap();
    Local {
        store,
        identity_store,
        identities,
        me: None,
        peers: KnownPeers::new(),
        activity: Activity::default(),
    }
}

/// The same peer, run by this person with their first device.
pub fn run_by(mut local: Local, who: Person) -> Local {
    local.me = Some(Me {
        identity: who.id(),
        device: who.device(0),
    });
    local
}

pub const OPENER_NODE: [u8; 32] = [0xa0; 32];
pub const ANSWERER_NODE: [u8; 32] = [0xb0; 32];

pub fn nodes(ours: [u8; 32], theirs: [u8; 32]) -> Nodes {
    Nodes { ours, theirs }
}

/// Send a message through a real frame, as a connection would.
pub fn over_the_wire(message: &Message) -> Message {
    let frame = encode_frame(message).unwrap();
    decode_message(&frame[4..]).unwrap()
}

/// Which way a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    Opener,
    Answerer,
}

/// Run a session between an opener and an answerer until both go quiet.
/// `watch` sees each message on its way, and may change it. Returns the
/// first error and which side hit it.
pub fn run(
    opener: &mut Local,
    answerer: &mut Local,
    watch: impl FnMut(To, &mut Message),
) -> Result<(), (To, SessionError)> {
    run_opener(opener, answerer, watch).map(|_| ())
}

/// `run`, keeping the opener's session to look at after.
pub fn run_opener(
    opener: &mut Local,
    answerer: &mut Local,
    mut watch: impl FnMut(To, &mut Message),
) -> Result<Session, (To, SessionError)> {
    let (mut open_side, first) =
        Session::open(opener.store.id(), nodes(OPENER_NODE, ANSWERER_NODE));
    let mut answer_side = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let mut queue: VecDeque<(To, Message)> = first.into_iter().map(|m| (To::Answerer, m)).collect();
    let mut steps = 0;
    while let Some((to, mut message)) = queue.pop_front() {
        steps += 1;
        assert!(steps < 1_000_000, "the session never ends");
        watch(to, &mut message);
        let message = over_the_wire(&message);
        let (session, local, back) = match to {
            To::Answerer => (&mut answer_side, &mut *answerer, To::Opener),
            To::Opener => (&mut open_side, &mut *opener, To::Answerer),
        };
        let replies = session.handle(message, local).map_err(|e| (to, e))?;
        queue.extend(replies.into_iter().map(|m| (back, m)));
    }
    assert!(open_side.is_idle() && answer_side.is_idle());
    if !open_side.is_closed() && !answer_side.is_closed() {
        assert!(open_side.is_finished(), "both sides said DONE");
    }
    Ok(open_side)
}

/// Feed messages to one session; return what it says back, or its error.
pub fn talk(
    session: &mut Session,
    local: &mut Local,
    messages: Vec<Message>,
) -> Result<Vec<Message>, SessionError> {
    let mut out = Vec::new();
    for message in messages {
        out.extend(session.handle(over_the_wire(&message), local)?);
    }
    Ok(out)
}

/// A peer holding a successor: its genesis and snapshot first, then the
/// entries it carries and the rest.
pub fn successor_peer(journal: &Journal, logs: &[Person], dir: &Path) -> Local {
    let identity_store = IdentityStore::open(&dir.join("identities")).unwrap();
    for person in logs {
        identity_store.add_many(&person.log()).unwrap();
    }
    let identities = identity_store.load_all().unwrap();
    let genesis = &journal.entries[0];
    let genesis_body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let mut store = JournalStore::create_successor(
        &dir.join("journal"),
        genesis,
        genesis_body,
        &journal.entries[1..],
        &identities,
        &BTreeSet::new(),
    )
    .unwrap();
    let rest: Vec<SignedEnvelope> = journal.entries[1..]
        .iter()
        .filter(|e| !store.knows(&e.id))
        .cloned()
        .collect();
    let bodies: Vec<Vec<u8>> = rest
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect();
    store.add_batch(&rest, &bodies, &identities).unwrap();
    Local {
        store,
        identity_store,
        identities,
        me: None,
        peers: KnownPeers::new(),
        activity: Activity::default(),
    }
}
