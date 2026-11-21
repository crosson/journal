// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::journal::*;
use common::same::assert_same_meaning;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_store::{JournalStore, StoreError};

/// Alice makes a topic, Carol joins and posts. Returns (journal, topic, post).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    (journal, topic, post)
}

fn folder(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("journal")
}

fn entry(journal: &Journal, id: Id) -> &SignedEnvelope {
    journal.entries.iter().find(|e| e.id == id).unwrap()
}

fn hash_of(journal: &Journal, id: Id) -> Id {
    entry(journal, id).envelope.body_hash.unwrap()
}

fn owner_ids(owners: &[Person]) -> BTreeSet<Id> {
    owners.iter().map(|p| p.id()).collect()
}

/// A store run by `owners`, given every entry and body in order.
fn store_with_all(journal: &Journal, dir: &tempfile::TempDir, owners: &[Person]) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = journal.bodies[&hash_of(journal, genesis.id)].clone();
    let owners = owner_ids(owners);
    let mut store =
        JournalStore::create(&folder(dir), genesis, &body, &journal.identities, &owners).unwrap();
    for e in &journal.entries[1..] {
        store.add_entry(e, &journal.identities).unwrap();
        if let Some(body) = e.envelope.body_hash.and_then(|h| journal.bodies.get(&h)) {
            store.add_body(body, &journal.identities).unwrap();
        }
    }
    store
}

/// Start `fork`'s folder from the parent's store.
fn start_fork(
    fork: &Journal,
    parent: &JournalStore,
    dir: &tempfile::TempDir,
    owners: &[Person],
) -> Result<JournalStore, StoreError> {
    let genesis = &fork.entries[0];
    let body = fork.bodies[&hash_of(fork, genesis.id)].clone();
    let owners = owner_ids(owners);
    JournalStore::create_fork(
        &folder(dir),
        genesis,
        &body,
        parent,
        &fork.identities,
        &owners,
    )
}

fn has_body(store: &JournalStore, hash: Id) -> bool {
    store.body(&hash).unwrap().is_some()
}

#[test]
fn a_fork_folder_holds_the_inherited_history() {
    let (journal, _, post) = forum();
    let parent_dir = tempfile::tempdir().unwrap();
    let parent = store_with_all(&journal, &parent_dir, &[]);
    let fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = start_fork(&fork, &parent, &dir, &[]).unwrap();
    assert_same_meaning(store.state(), &fork.build(), "new fork");
    assert_eq!(store.placed().len(), fork.entries.len());
    assert!(has_body(&store, hash_of(&journal, post)));
    drop(store);
    let owners = BTreeSet::new();
    let reopened =
        JournalStore::open(&folder(&dir), &fork.id(), &fork.identities, &owners).unwrap();
    assert_same_meaning(reopened.state(), &fork.build(), "reopened fork");
}

#[test]
fn the_parents_later_entries_stay_out() {
    let (mut journal, _, post) = forum();
    let fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    let later = journal.add(BOB, &comment(post), &[post]);
    let parent_dir = tempfile::tempdir().unwrap();
    let parent = store_with_all(&journal, &parent_dir, &[]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start_fork(&fork, &parent, &dir, &[]).unwrap();
    assert!(
        !store.knows(&later),
        "only history up to the split is copied"
    );
    let _ = store.add_entry(entry(&journal, later), &fork.identities);
    assert!(!store.knows(&later));
    assert_same_meaning(store.state(), &fork.build(), "fork");
}

#[test]
fn our_pruned_words_come_back_in_a_fork() {
    let (mut journal, _, post) = forum();
    let fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    journal.add(ALICE, &prune(post), &[post]);
    let hash = hash_of(&journal, post);
    // Carol's own copy: the parent pruned it, so she keeps it aside.
    let parent_dir = tempfile::tempdir().unwrap();
    let parent = store_with_all(&journal, &parent_dir, &[CAROL]);
    assert!(!has_body(&parent, hash));
    assert!(parent.kept_body(&hash).unwrap().is_some());
    let dir = tempfile::tempdir().unwrap();
    let store = start_fork(&fork, &parent, &dir, &[CAROL]).unwrap();
    assert!(
        has_body(&store, hash),
        "the fork has no prune, so it wants them"
    );
    assert!(store.state().missing_bodies.is_empty());
}

#[test]
fn only_a_fork_of_that_journal_starts_from_it() {
    let (journal, _, post) = forum();
    let parent_dir = tempfile::tempdir().unwrap();
    let parent = store_with_all(&journal, &parent_dir, &[]);
    let other = Journal::with_admins(&[ALICE.id()], knobs());
    let elsewhere = other.fork(ERIN, &[ERIN.id()], knobs(), &[other.id()]);
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        start_fork(&elsewhere, &parent, &dir, &[]),
        Err(StoreError::NotAFork)
    ));
    assert!(matches!(
        start_fork(&other, &parent, &dir, &[]),
        Err(StoreError::NotAFork)
    ));
    let fine = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    assert!(start_fork(&fine, &parent, &dir, &[]).is_ok());
}

#[test]
fn a_newcomer_starts_a_fork_from_a_peers_history() {
    let (mut journal, _, post) = forum();
    let fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    // The peer also sends an entry from after the split: it is left out.
    let later = journal.add(BOB, &comment(post), &[post]);
    let bodies: Vec<Vec<u8>> = journal.bodies.values().cloned().collect();
    let genesis = &fork.entries[0];
    let body = fork.bodies[&hash_of(&fork, genesis.id)].clone();
    let dir = tempfile::tempdir().unwrap();
    let store = JournalStore::create_fork_from(
        &folder(&dir),
        genesis,
        &body,
        &journal.entries,
        &bodies,
        &fork.identities,
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(!store.knows(&later));
    assert!(has_body(&store, hash_of(&journal, post)));
    assert_same_meaning(store.state(), &fork.build(), "fork from a peer");
}

#[test]
fn a_peers_history_with_a_gap_starts_nothing() {
    let (journal, topic, post) = forum();
    let fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[post]);
    let holed: Vec<SignedEnvelope> = journal
        .entries
        .iter()
        .filter(|e| e.id != topic)
        .cloned()
        .collect();
    let bodies: Vec<Vec<u8>> = journal.bodies.values().cloned().collect();
    let genesis = &fork.entries[0];
    let body = fork.bodies[&hash_of(&fork, genesis.id)].clone();
    let dir = tempfile::tempdir().unwrap();
    let made = JournalStore::create_fork_from(
        &folder(&dir),
        genesis,
        &body,
        &holed,
        &bodies,
        &fork.identities,
        &BTreeSet::new(),
    );
    assert!(made.is_err());
}
