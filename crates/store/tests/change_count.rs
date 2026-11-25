// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The change count goes up only when a reader could see something new.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_store::JournalStore;

fn start(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let folder = dir.path().join("journal");
    let none = BTreeSet::new();
    JournalStore::create(&folder, genesis, body, &journal.identities, &none).unwrap()
}

fn entry(journal: &Journal, id: Id) -> SignedEnvelope {
    journal.entries.iter().find(|e| e.id == id).unwrap().clone()
}

/// Give entries and all their bodies in one batch.
fn give(store: &mut JournalStore, journal: &Journal, ids: &[Id]) {
    let entries: Vec<SignedEnvelope> = ids.iter().map(|id| entry(journal, *id)).collect();
    let bodies: Vec<Vec<u8>> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect();
    store
        .add_batch(&entries, &bodies, &journal.identities)
        .unwrap();
}

#[test]
fn new_posts_count_and_repeats_do_not() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add(ALICE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    assert_eq!(store.change_count(), 0, "a fresh store starts at 0");
    give(&mut store, &journal, &[topic]);
    assert_eq!(store.change_count(), 1);
    give(&mut store, &journal, &[post]);
    assert_eq!(store.change_count(), 2);
    give(&mut store, &journal, &[post]);
    assert_eq!(store.change_count(), 2, "a repeat changes nothing");
}

#[test]
fn an_entry_waiting_for_its_parent_counts_only_once_placed() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add(ALICE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give(&mut store, &journal, &[post]);
    assert_eq!(store.change_count(), 0, "nothing to see yet");
    give(&mut store, &journal, &[topic]);
    assert_eq!(store.change_count(), 1, "both show up at once");
}

#[test]
fn reopening_starts_at_zero() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give(&mut store, &journal, &[topic]);
    drop(store);
    let folder = dir.path().join("journal");
    let none = BTreeSet::new();
    let store = JournalStore::open(&folder, &journal.id(), &journal.identities, &none).unwrap();
    assert_eq!(store.change_count(), 0);
}

#[test]
fn only_profile_changes_count_as_profile_changes() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add(ALICE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give(&mut store, &journal, &[topic, post]);
    assert_eq!(store.profile_count(), 0, "posts are not names");
    store.profile_changed();
    assert_eq!(store.profile_count(), 1);
    assert_eq!(store.change_count(), 2, "readers see names too");
}
