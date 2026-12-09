// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Sessions over real iroh connections on this machine, no relays.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::forum::*;
use common::journal::*;
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_core::{Id, SignedEnvelope};
use journal_sync::blocks::{Blocks, Why};
use journal_sync::gate::MOST_SESSIONS_EACH;
use journal_sync::net::{ALPN, Ending, Journals, NetError, Shared, SyncProtocol, sync_with};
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
    server_with(local, Blocks::new()).await
}

/// The same, with this block list.
async fn server_with(local: Local, blocks: Blocks) -> (Endpoint, Shared, Router) {
    let endpoint = endpoint().await;
    let shared: Shared = Arc::new(Mutex::new(local));
    let journals = Journals::one(shared.clone()).unwrap();
    let router = Router::builder(endpoint.clone())
        .accept(ALPN, SyncProtocol::new(endpoint.clone(), journals, blocks))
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

/// The server notes its side when the session ends, maybe a moment after
/// the client's side returns.
async fn wait_until_idle(shared: &Shared) {
    for _ in 0..100 {
        if shared.lock().unwrap().activity.running == 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn both_ends_note_a_finished_sync() {
    let journal = mixed_forum(3, 10);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let (server_end, b, _router) =
        server(peer(&journal, all, &EVERYONE, &dir.path().join("b"))).await;
    let a: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &[],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    assert_eq!(a.lock().unwrap().activity.last_synced, None);
    let client = endpoint().await;
    sync_with(&client, addr(&server_end), &a).await.unwrap();
    wait_until_idle(&b).await;
    for side in [&a, &b] {
        let activity = side.lock().unwrap().activity.clone();
        assert_eq!(activity.running, 0);
        assert!(activity.last_synced.is_some());
        assert_eq!(activity.done_after(0).len(), 1, "one sync, noted");
    }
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

/// A node that holds open all the sessions it may gets no more, but
/// other nodes still sync.
#[tokio::test(flavor = "multi_thread")]
async fn one_node_cannot_take_every_session() {
    let journal = busy_forum(2, 20);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let blocks = Blocks::new();
    let (server_end, _, _router) = server_with(
        peer(&journal, all, &EVERYONE, &dir.path().join("b")),
        blocks.clone(),
    )
    .await;
    let greedy = endpoint().await;
    let connection = greedy.connect(addr(&server_end), ALPN).await.unwrap();
    let mut held = Vec::new();
    for _ in 0..MOST_SESSIONS_EACH {
        let (mut send, recv) = connection.open_bi().await.unwrap();
        // Part of a length, so the server waits for the rest.
        send.write_all(&[0, 0]).await.unwrap();
        held.push((send, recv));
    }
    let (send, recv) = held.last_mut().unwrap();
    send.write_all(&[0]).await.unwrap();
    let still_open = tokio::time::timeout(Duration::from_secs(1), recv.read_to_end(1024)).await;
    assert!(still_open.is_err(), "a held session ended");

    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    send.write_all(&[0, 0]).await.unwrap();
    let turned_away = tokio::time::timeout(Duration::from_secs(10), recv.read_to_end(1024)).await;
    assert!(turned_away.is_ok_and(|read| read.unwrap_or_default().is_empty()));
    assert!(blocks.is_blocked(greedy.id().as_bytes(), Instant::now()));
    let whys: Vec<Why> = blocks
        .automatic(Instant::now())
        .iter()
        .map(|(_, b)| b.why)
        .collect();
    assert_eq!(whys, [Why::TooManySessions]);

    let other = endpoint().await;
    let a: Shared = Arc::new(Mutex::new(peer(
        &journal,
        &[],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let ending = sync_with(&other, addr(&server_end), &a).await.unwrap();
    assert_eq!(ending, Ending::Finished);
    drop(held);
    greedy.close().await;
    other.close().await;
    server_end.close().await;
}

/// A node that sends junk when it connects to us is blocked: its next
/// sync gets nothing, but other nodes still sync.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_sends_us_junk_is_blocked() {
    let journal = busy_forum(2, 20);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let blocks = Blocks::new();
    let (server_end, _, _router) = server_with(
        peer(&journal, all, &EVERYONE, &dir.path().join("b")),
        blocks.clone(),
    )
    .await;
    let evil = endpoint().await;
    let connection = evil.connect(addr(&server_end), ALPN).await.unwrap();
    let (mut send, mut recv) = connection.open_bi().await.unwrap();
    send.write_all(&[0, 0, 0, 3, 0xff, 0xff, 0xff])
        .await
        .unwrap();
    let _ = recv.read_to_end(1024).await;
    connection.close(0u32.into(), b"done");
    let evil_id = *evil.id().as_bytes();
    for _ in 0..50 {
        if blocks.is_blocked(&evil_id, Instant::now()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(blocks.is_blocked(&evil_id, Instant::now()));
    let whys: Vec<Why> = blocks
        .automatic(Instant::now())
        .iter()
        .map(|(_, b)| b.why)
        .collect();
    assert_eq!(whys, [Why::BadData]);

    let local = |name: &str| -> Shared {
        Arc::new(Mutex::new(peer(
            &journal,
            &[],
            &EVERYONE,
            &dir.path().join(name),
        )))
    };
    let (evil_local, other_local) = (local("evil"), local("other"));
    let refused = sync_with(&evil, addr(&server_end), &evil_local).await;
    assert!(matches!(refused, Err(NetError::BlockedUs)), "{refused:?}");
    assert!(placed(&evil_local).len() < placed_count(&journal, &dir));
    let other = endpoint().await;
    let ending = sync_with(&other, addr(&server_end), &other_local)
        .await
        .unwrap();
    assert_eq!(ending, Ending::Finished);
    evil.close().await;
    other.close().await;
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

/// One endpoint serves two journals; each stream gets the one it names.
#[tokio::test(flavor = "multi_thread")]
async fn one_endpoint_serves_many_journals() {
    let first = busy_forum(3, 20);
    let second = mixed_forum(4, 20);
    let dir = tempfile::tempdir().unwrap();
    let full_first: Shared = Arc::new(Mutex::new(peer(
        &first,
        &first.entries[1..],
        &EVERYONE,
        &dir.path().join("f1"),
    )));
    let full_second: Shared = Arc::new(Mutex::new(peer(
        &second,
        &second.entries[1..],
        &EVERYONE,
        &dir.path().join("f2"),
    )));
    let journals = Journals::new();
    journals.add(full_first.clone()).unwrap();
    journals.add(full_second.clone()).unwrap();
    let server_end = endpoint().await;
    let _router = Router::builder(server_end.clone())
        .accept(
            ALPN,
            SyncProtocol::new(server_end.clone(), journals, Blocks::new()),
        )
        .spawn();
    let client = endpoint().await;

    let a: Shared = Arc::new(Mutex::new(peer(
        &first,
        &[],
        &EVERYONE,
        &dir.path().join("a"),
    )));
    let b: Shared = Arc::new(Mutex::new(peer(
        &second,
        &[],
        &EVERYONE,
        &dir.path().join("b"),
    )));
    assert_eq!(
        sync_with(&client, addr(&server_end), &a).await.unwrap(),
        Ending::Finished
    );
    assert_eq!(
        sync_with(&client, addr(&server_end), &b).await.unwrap(),
        Ending::Finished
    );
    assert_eq!(placed(&a), placed(&full_first));
    assert_eq!(placed(&b), placed(&full_second));

    // A journal the server doesn't have: a different genesis.
    let third = Journal::with_admins(&[ALICE.id()], knobs());
    assert!(third.id() != first.id() && third.id() != second.id());
    let c: Shared = Arc::new(Mutex::new(peer(
        &third,
        &[],
        &EVERYONE,
        &dir.path().join("c"),
    )));
    assert_eq!(
        sync_with(&client, addr(&server_end), &c).await.unwrap(),
        Ending::Closed
    );
    client.close().await;
    server_end.close().await;
}
