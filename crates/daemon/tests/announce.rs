// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A new entry reaches online peers by gossip in seconds, not at the next
//! re-sync (SPEC §14.4). Real nodes on this machine, in LAN mode.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "../../sync/tests/support/peers.rs"]
mod peers;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::forum::*;
use common::journal::*;
use journal_daemon::content;
use journal_daemon::read;
use journal_daemon::write::writer_for;
use journal_daemon::{Network, Node, PeerAddr};
use journal_sync::live::LiveConfig;
use journal_sync::net::Shared;
use peers::*;

fn here(node: &Node) -> PeerAddr {
    let addr = node.addresses().into_iter().find(SocketAddr::is_ipv4);
    PeerAddr {
        id: node.id(),
        addr,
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

/// The re-sync timer is an hour away, so only an announce can bring it.
fn an_hour() -> LiveConfig {
    LiveConfig {
        resync_every: Duration::from_secs(3600),
        ..LiveConfig::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_post_reaches_a_peer_in_seconds() {
    let journal = mixed_forum(5, 20);
    let dir = tempfile::tempdir().unwrap();
    let alice: Shared = Arc::new(Mutex::new(run_by(
        peer(
            &journal,
            &journal.entries[1..],
            &EVERYONE,
            &dir.path().join("a"),
        ),
        ALICE,
    )));
    let bob: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("b"),
    )));
    let id = alice.lock().unwrap().store.id();
    let mut a = Node::start([1; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    a.serve(alice.clone(), &[], an_hour()).await.unwrap();
    let mut b = Node::start([2; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    b.serve(bob.clone(), &[here(&a)], an_hour()).await.unwrap();
    // Bob joins Alice's gossip topic.
    let bob_id = b.id();
    let met = || alice.lock().unwrap().peers.ids().contains(&bob_id);
    assert!(eventually(20, met).await, "bob joined the topic");

    let (post, wrote) = {
        let mut local = alice.lock().unwrap();
        let topic = read::topics(&local.store).unwrap()[0].id;
        let mut writer = writer_for(&mut local).unwrap();
        let post = content::post(&mut writer, &topic, "Hi", "news", &[]).unwrap();
        (post, writer.wrote)
    };
    assert_eq!(wrote, vec![post], "the writer kept what it wrote");
    a.announce(&id, &wrote);

    let bob_has_it = || bob.lock().unwrap().store.knows(&post);
    assert!(eventually(20, bob_has_it).await, "the post came by gossip");
    a.close().await;
    b.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_journal_has_no_announcer() {
    let mut knobs = knobs();
    knobs.visibility = journal_core::journal::Visibility::Private;
    knobs.admission = journal_core::journal::Admission::Invite;
    let journal = Journal::with_knobs(knobs);
    let dir = tempfile::tempdir().unwrap();
    let local: Shared = Arc::new(Mutex::new(run_by(
        peer(&journal, &[], &EVERYONE, dir.path()),
        ALICE,
    )));
    let id = local.lock().unwrap().store.id();
    let mut a = Node::start([3; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    a.serve(local, &[], an_hour()).await.unwrap();
    // Its topic would show non-members who is active (SPEC §14.7).
    assert!(a.announcer(&id).is_none());
    a.close().await;
}
