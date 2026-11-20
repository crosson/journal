// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Sessions over real iroh connections on this machine, no relays.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use common::forum::*;
use common::journal::*;
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_core::{Id, SignedEnvelope};
use journal_sync::net::{ALPN, Ending, Shared, SyncProtocol, sync_with};
use journal_sync::session::Local;
use peers::*;

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap()
}

/// Start serving this peer. Keep the router alive as long as it serves.
async fn server(local: Local) -> (Endpoint, Shared, Router) {
    let endpoint = endpoint().await;
    let shared: Shared = Arc::new(Mutex::new(local));
    let router = Router::builder(endpoint.clone())
        .accept(ALPN, SyncProtocol::new(endpoint.clone(), shared.clone()))
        .spawn();
    (endpoint, shared, router)
}

fn addr(endpoint: &Endpoint) -> EndpointAddr {
    endpoint.addr()
}

fn ids(entries: &[SignedEnvelope]) -> BTreeSet<Id> {
    entries.iter().map(|e| e.id).collect()
}

fn placed(shared: &Shared) -> BTreeSet<Id> {
    ids(shared.lock().unwrap().store.placed())
}

#[tokio::test(flavor = "multi_thread")]
async fn two_peers_sync_over_quic() {
    let journal = mixed_forum(7, 60);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let half = all.len() / 2;
    let (server_end, b, _router) = server(peer(
        &journal,
        &all[half..],
        &EVERYONE,
        &dir.path().join("b"),
    ))
    .await;
    let a: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &all[..half],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let client = endpoint().await;
    let ending = sync_with(&client, addr(&server_end), &a).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    let truth = peer(&journal, all, &EVERYONE, &dir.path().join("t"));
    assert_eq!(placed(&a), ids(truth.store.placed()));
    assert_eq!(placed(&b), ids(truth.store.placed()));
    assert_eq!(a.lock().unwrap().store.view(), truth.store.view());
    client.close().await;
    server_end.close().await;
}

fn private_forum() -> Journal {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add_with_words(ALICE, &new_post(topic), &[topic], "members only");
    journal
}

#[tokio::test(flavor = "multi_thread")]
async fn members_sync_a_private_journal_and_others_get_nothing() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let bob = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("b")), BOB);
    let (server_end, _, _router) = server(bob).await;
    let client = endpoint().await;

    let alice: Shared = Arc::new(Mutex::new(run_by(
        peer(&journal, &[], &EVERYONE, &dir.path().join("a")),
        ALICE,
    )));
    let ending = sync_with(&client, addr(&server_end), &alice).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    assert_eq!(placed(&alice), ids(&journal.entries));

    let erin: Shared = Arc::new(Mutex::new(run_by(
        peer(&journal, &[], &EVERYONE, &dir.path().join("e")),
        ERIN,
    )));
    let ending = sync_with(&client, addr(&server_end), &erin).await.unwrap();
    assert_eq!(ending, Ending::Closed);
    assert_eq!(placed(&erin).len(), 1, "only her own genesis copy");
    client.close().await;
    server_end.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_sending_junk_is_dropped_and_others_still_sync() {
    let journal = busy_forum(2, 20);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let (server_end, _, _router) =
        server(peer(&journal, all, &EVERYONE, &dir.path().join("b"))).await;
    let client = endpoint().await;

    let connection = client.connect(addr(&server_end), ALPN).await.unwrap();
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    send.write_all(&[0, 0, 0, 3, 0xff, 0xff, 0xff])
        .await
        .unwrap();
    // The server drops the stream without a word.
    let answer = recv.read_to_end(1024).await.unwrap_or_default();
    assert!(answer.is_empty(), "{answer:?}");
    connection.close(0u32.into(), b"done");

    let a: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &[],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let ending = sync_with(&client, addr(&server_end), &a).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    assert_eq!(placed(&a).len(), placed_count(&journal, &dir));
    client.close().await;
    server_end.close().await;
}

/// How many entries a peer with everything places.
fn placed_count(journal: &Journal, dir: &tempfile::TempDir) -> usize {
    peer(
        journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("t"),
    )
    .store
    .placed()
    .len()
}

/// The opener has it all and needs nothing; it must still wait until the
/// answerer has fetched everything before hanging up.
#[tokio::test(flavor = "multi_thread")]
async fn the_answerer_catches_up_before_the_opener_hangs_up() {
    let journal = mixed_forum(8, 60);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let (server_end, b, _router) =
        server(peer(&journal, &[], &EVERYONE, &dir.path().join("b"))).await;
    let a: Shared = Arc::new(Mutex::new(peer(
        &journal,
        all,
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let client = endpoint().await;
    let ending = sync_with(&client, addr(&server_end), &a).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    assert_eq!(placed(&b), placed(&a));
    client.close().await;
    server_end.close().await;
}
