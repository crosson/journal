// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Real nodes on this machine, in LAN mode: no relays, no lookup.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "../../sync/tests/support/peers.rs"]
mod peers;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use common::forum::*;
use journal_daemon::{Network, Node, PeerAddr};
use journal_sync::live::LiveConfig;
use journal_sync::net::{Ending, Shared};
use peers::*;

fn here(node: &Node) -> PeerAddr {
    let addr = node.addresses().into_iter().find(SocketAddr::is_ipv4);
    PeerAddr {
        id: node.id(),
        addr,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_syncs_with_another_by_address() {
    let journal = mixed_forum(12, 40);
    let dir = tempfile::tempdir().unwrap();
    let full: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let empty: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &[],
        &EVERYONE,
        &dir.path().join("b"),
    )));
    let mut a = Node::start([1; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    a.serve(full.clone(), &[], LiveConfig::default())
        .await
        .unwrap();
    let b = Node::start([2; 32], Network::Lan { port: 0 })
        .await
        .unwrap();

    let ending = b.sync_once(&empty, &here(&a)).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    let placed = |s: &Shared| s.lock().unwrap().store.placed().len();
    assert_eq!(placed(&empty), placed(&full));
    a.close().await;
    b.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_node_key_sets_the_node_id() {
    let one = Node::start([7; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    let id = one.id();
    one.close().await;
    let again = Node::start([7; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    assert_eq!(again.id(), id);
    let other = Node::start([8; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    assert_ne!(other.id(), id);
    again.close().await;
    other.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_journal_no_longer_served_is_not_shared() {
    let journal = mixed_forum(12, 40);
    let dir = tempfile::tempdir().unwrap();
    let full: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let empty: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &[],
        &EVERYONE,
        &dir.path().join("b"),
    )));
    let mut a = Node::start([1; 32], Network::Lan { port: 0 })
        .await
        .unwrap();
    a.serve(full.clone(), &[], LiveConfig::default())
        .await
        .unwrap();
    let id = full.lock().unwrap().store.id();
    a.unserve(&id).unwrap();
    let b = Node::start([2; 32], Network::Lan { port: 0 })
        .await
        .unwrap();

    let ending = b.sync_once(&empty, &here(&a)).await.unwrap();
    assert_eq!(ending, Ending::Closed, "the node turned us away");
    let placed = |s: &Shared| s.lock().unwrap().store.placed().len();
    assert!(placed(&empty) < placed(&full), "nothing came over");
    a.close().await;
    b.close().await;
}
