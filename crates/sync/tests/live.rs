// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Live updates over real endpoints on this machine: gossip for public
//! journals, a timer for private ones.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::forum::*;
use common::journal::*;
use iroh::Endpoint;
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::Connection;
use iroh::endpoint::presets;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh_gossip::Gossip;
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_core::{Id, SignedEnvelope};
use journal_sync::blocks::Blocks;
use journal_sync::live::{Limits, Live, LiveConfig, Peer};
use journal_sync::net::{ALPN, Journals, Shared, SyncProtocol};
use journal_sync::session::Local;
use peers::*;

/// One running peer: its endpoint, journal, and the protocols it answers.
struct Node {
    endpoint: Endpoint,
    local: Shared,
    gossip: Gossip,
    blocks: Blocks,
    _router: Router,
}

impl Node {
    async fn start(local: Local, lookup: &MemoryLookup) -> Node {
        let endpoint = Endpoint::builder(presets::Minimal)
            .address_lookup(lookup.clone())
            .bind()
            .await
            .unwrap();
        lookup.add_endpoint_info(endpoint.addr());
        let local: Shared = Arc::new(Mutex::new(local));
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let blocks = Blocks::new();
        let journals = Journals::one(local.clone()).unwrap();
        let router = Router::builder(endpoint.clone())
            .accept(
                ALPN,
                SyncProtocol::new(endpoint.clone(), journals, blocks.clone()),
            )
            .accept(iroh_gossip::ALPN, gossip.clone())
            .spawn();
        Node {
            endpoint,
            local,
            gossip,
            blocks,
            _router: router,
        }
    }

    fn id(&self) -> Peer {
        *self.endpoint.id().as_bytes()
    }

    async fn live(&self, peers: &[Peer], resync_every: Duration) -> Live {
        let config = LiveConfig {
            limits: Limits {
                cooldown: Duration::from_millis(200),
                retry_after: Duration::from_millis(200),
                max_wait: Duration::from_secs(1),
            },
            resync_every,
            resync_jitter: Duration::ZERO,
            tick: Duration::from_millis(100),
        };
        Live::start(
            self.endpoint.clone(),
            &self.gossip,
            self.local.clone(),
            peers,
            config,
            self.blocks.clone(),
        )
        .await
        .unwrap()
    }

    fn knows(&self, id: &Id) -> bool {
        self.local.lock().unwrap().store.knows(id)
    }

    /// Place a new entry, as if we just wrote it.
    fn take(&self, journal: &Journal, entry: &SignedEnvelope) {
        let mut local = self.local.lock().unwrap();
        let bodies: Vec<Vec<u8>> = entry
            .envelope
            .body_hash
            .map(|hash| journal.bodies[&hash].clone())
            .into_iter()
            .collect();
        let identities = local.identities.clone();
        local
            .store
            .add_batch(std::slice::from_ref(entry), &bodies, &identities)
            .unwrap();
    }
}

/// Wait up to `seconds` for the test to hold.
async fn eventually(seconds: u64, check: impl Fn() -> bool) -> bool {
    for _ in 0..seconds * 10 {
        if check() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    check()
}

const AN_HOUR: Duration = Duration::from_secs(3600);

#[tokio::test(flavor = "multi_thread")]
async fn a_new_entry_spreads_by_gossip() {
    let journal = mixed_forum(9, 30);
    let (before, last) = journal.entries.split_at(journal.entries.len() - 1);
    let new_entry = &last[0];
    let dir = tempfile::tempdir().unwrap();
    let lookup = MemoryLookup::new();
    let mut nodes = Vec::new();
    for name in ["a", "b", "c"] {
        let local = peer(&journal, &before[1..], &EVERYONE, &dir.path().join(name));
        nodes.push(Node::start(local, &lookup).await);
    }
    let a = &nodes[0];
    // The timer is an hour away, so only gossip can bring the entry now.
    let live_a = a.live(&[], AN_HOUR).await;
    let live_b = nodes[1].live(&[a.id()], AN_HOUR).await;
    let live_c = nodes[2].live(&[a.id()], AN_HOUR).await;
    assert!(live_a.uses_gossip());
    assert!(
        eventually(20, || live_a.peers().len() == 2).await,
        "b and c joined"
    );

    a.take(&journal, new_entry);
    live_a.announce(&[new_entry.id]).await.unwrap();
    let everyone_has_it = || nodes.iter().all(|node| node.knows(&new_entry.id));
    assert!(eventually(20, everyone_has_it).await);
    drop((live_a, live_b, live_c));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_journal_keeps_up_by_timer_alone() {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add_with_words(ALICE, &new_post(topic), &[topic], "members only");
    let (before, last) = journal.entries.split_at(journal.entries.len() - 1);
    let new_entry = &last[0];
    let dir = tempfile::tempdir().unwrap();
    let lookup = MemoryLookup::new();
    let alice = run_by(
        peer(&journal, &before[1..], &EVERYONE, &dir.path().join("a")),
        ALICE,
    );
    let bob = run_by(
        peer(&journal, &before[1..], &EVERYONE, &dir.path().join("b")),
        BOB,
    );
    let a = Node::start(alice, &lookup).await;
    let b = Node::start(bob, &lookup).await;
    let live_a = a.live(&[], AN_HOUR).await;
    let live_b = b.live(&[a.id()], Duration::from_millis(500)).await;
    assert!(!live_a.uses_gossip() && !live_b.uses_gossip());

    a.take(&journal, new_entry);
    live_a.announce(&[new_entry.id]).await.unwrap();
    assert!(eventually(20, || b.knows(&new_entry.id)).await);
    drop((live_a, live_b));
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_soon_brings_a_new_entry_to_a_peer() {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add_with_words(ALICE, &new_post(topic), &[topic], "right away");
    let (before, last) = journal.entries.split_at(journal.entries.len() - 1);
    let new_entry = &last[0];
    let dir = tempfile::tempdir().unwrap();
    let lookup = MemoryLookup::new();
    let alice = run_by(
        peer(&journal, &before[1..], &EVERYONE, &dir.path().join("a")),
        ALICE,
    );
    let bob = run_by(
        peer(&journal, &before[1..], &EVERYONE, &dir.path().join("b")),
        BOB,
    );
    let a = Node::start(alice, &lookup).await;
    let b = Node::start(bob, &lookup).await;
    // No gossip and no timer for an hour. Alice learns of Bob after her
    // first round, so nothing else would make her sync with him.
    let live_b = b.live(&[], AN_HOUR).await;
    let live_a = a.live(&[], AN_HOUR).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    a.local.lock().unwrap().peers.add(b.id(), None);

    a.take(&journal, new_entry);
    assert!(!eventually(5, || b.knows(&new_entry.id)).await, "not yet");
    live_a.sync_soon();
    assert!(eventually(20, || b.knows(&new_entry.id)).await);
    drop((live_a, live_b));
}

/// Answers every stream with junk.
#[derive(Debug, Clone)]
struct Junk;

impl ProtocolHandler for Junk {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, _recv)) = connection.accept_bi().await {
            let _ = send.write_all(&[0, 0, 0, 3, 0xff, 0xff, 0xff]).await;
            let _ = send.finish();
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_misbehaves_gets_blocked() {
    let journal = busy_forum(1, 10);
    let dir = tempfile::tempdir().unwrap();
    let lookup = MemoryLookup::new();
    let evil = Endpoint::builder(presets::Minimal)
        .address_lookup(lookup.clone())
        .bind()
        .await
        .unwrap();
    lookup.add_endpoint_info(evil.addr());
    let _evil_router = Router::builder(evil.clone()).accept(ALPN, Junk).spawn();
    let evil_id = *evil.id().as_bytes();

    let b = Node::start(
        peer(&journal, &journal.entries[1..], &EVERYONE, dir.path()),
        &lookup,
    )
    .await;
    let live_b = b.live(&[evil_id], Duration::from_millis(300)).await;
    assert!(eventually(20, || live_b.is_blocked(&evil_id)).await);
    drop(live_b);
}

#[tokio::test(flavor = "multi_thread")]
async fn known_peers_are_tried_at_the_start() {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add_with_words(ALICE, &new_post(topic), &[topic], "while you were away");
    let dir = tempfile::tempdir().unwrap();
    let lookup = MemoryLookup::new();
    let entries = &journal.entries;
    let alice = run_by(
        peer(&journal, &entries[1..], &EVERYONE, &dir.path().join("a")),
        ALICE,
    );
    let bob = run_by(
        peer(
            &journal,
            &entries[1..entries.len() - 1],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    let a = Node::start(alice, &lookup).await;
    let b = Node::start(bob, &lookup).await;
    let live_a = a.live(&[], AN_HOUR).await;
    // No gossip and no timer for an hour: only the try at the start can
    // bring Bob what Alice wrote while he was closed.
    let live_b = b.live(&[a.id()], AN_HOUR).await;
    assert!(eventually(20, || b.knows(&post)).await);
    drop((live_a, live_b));
}
