// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! "Journal X changed" alerts.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::journal::*;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_daemon::alerts::Alerts;
use journal_store::{IdentityStore, JournalStore};
use journal_sync::activity::Activity;
use journal_sync::net::Shared;
use journal_sync::peers::KnownPeers;
use journal_sync::session::Local;

/// A journal with one topic, and a post not given to the store yet.
fn journal() -> (Journal, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add(ALICE, &new_post(topic), &[topic]);
    (journal, post)
}

/// The journal up to its topic, shared as sync shares it.
fn shared(journal: &Journal, dir: &Path) -> Shared {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let mut store = JournalStore::create(
        &dir.join("journal"),
        genesis,
        body,
        &journal.identities,
        &BTreeSet::new(),
    )
    .unwrap();
    give(&mut store, journal, 1);
    let local = Local {
        store,
        identity_store: IdentityStore::open(&dir.join("identities")).unwrap(),
        identities: journal.identities.clone(),
        me: None,
        peers: KnownPeers::new(),
        activity: Activity::default(),
    };
    Arc::new(Mutex::new(local))
}

/// Give the store the entry at this place in the journal.
fn give(store: &mut JournalStore, journal: &Journal, at: usize) {
    let entry: &SignedEnvelope = &journal.entries[at];
    let bodies: Vec<Vec<u8>> = entry
        .envelope
        .body_hash
        .map(|hash| journal.bodies[&hash].clone())
        .into_iter()
        .collect();
    store
        .add_batch(std::slice::from_ref(entry), &bodies, &journal.identities)
        .unwrap();
}

fn add_post(local: &Shared, journal: &Journal) {
    give(&mut local.lock().unwrap().store, journal, 2);
}

#[test]
fn a_change_gives_one_alert() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let local = shared(&journal, dir.path());
    let alerts = Alerts::new();
    alerts.watch(journal.id(), local.clone());
    assert_eq!(alerts.changed(), Vec::<Id>::new(), "nothing new yet");
    add_post(&local, &journal);
    assert_eq!(alerts.changed(), vec![journal.id()]);
    assert_eq!(alerts.changed(), Vec::<Id>::new(), "only once");
}

#[test]
fn a_busy_journal_is_caught_next_time() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let local = shared(&journal, dir.path());
    let alerts = Alerts::new();
    alerts.watch(journal.id(), local.clone());
    add_post(&local, &journal);
    let busy = local.lock().unwrap();
    assert_eq!(alerts.changed(), Vec::<Id>::new());
    drop(busy);
    assert_eq!(alerts.changed(), vec![journal.id()]);
}

#[test]
fn a_journal_no_longer_watched_gives_no_alerts() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let local = shared(&journal, dir.path());
    let alerts = Alerts::new();
    alerts.watch(journal.id(), local.clone());
    alerts.stop_watching(&journal.id());
    add_post(&local, &journal);
    assert_eq!(alerts.changed(), Vec::<Id>::new());
}

#[test]
fn watching_again_swaps_in_the_new_copy() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let old = shared(&journal, &dir.path().join("old"));
    let new = shared(&journal, &dir.path().join("new"));
    let alerts = Alerts::new();
    alerts.watch(journal.id(), old.clone());
    alerts.watch(journal.id(), new.clone());
    add_post(&old, &journal);
    assert_eq!(alerts.changed(), Vec::<Id>::new(), "the old copy is gone");
    add_post(&new, &journal);
    assert_eq!(alerts.changed(), vec![journal.id()]);
}

#[tokio::test]
async fn the_watcher_sends_alerts_by_itself() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let local = shared(&journal, dir.path());
    let alerts = Alerts::new();
    alerts.watch(journal.id(), local.clone());
    let mut receive = alerts.start(Duration::from_millis(10));
    add_post(&local, &journal);
    let wait = Duration::from_secs(5);
    let got = tokio::time::timeout(wait, receive.recv()).await.unwrap();
    assert_eq!(got, Some(journal.id()));
}

#[tokio::test]
async fn the_watcher_stops_when_nobody_listens() {
    let (journal, _) = journal();
    let dir = tempfile::tempdir().unwrap();
    let local = shared(&journal, dir.path());
    let alerts = Alerts::new();
    alerts.watch(journal.id(), local.clone());
    let receive = alerts.start(Duration::from_millis(10));
    drop(receive);
    drop(alerts);
    // Once the watcher stops, nothing else holds the journal.
    for _ in 0..500 {
        if Arc::strong_count(&local) == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the watcher kept running");
}
