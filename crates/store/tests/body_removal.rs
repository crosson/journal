// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::journal::*;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope, sign_envelope};
use journal_store::{BodyVerdict, JournalStore};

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

fn reopen_as(journal: &Journal, dir: &tempfile::TempDir, owners: &[Person]) -> JournalStore {
    let owners = owner_ids(owners);
    JournalStore::open(&folder(dir), &journal.id(), &journal.identities, &owners).unwrap()
}

fn has_body(store: &JournalStore, hash: Id) -> bool {
    store.body(&hash).unwrap().is_some()
}

fn has_kept(store: &JournalStore, hash: Id) -> bool {
    store.kept_body(&hash).unwrap().is_some()
}

#[test]
fn a_delete_drops_the_body() {
    let (mut journal, _, post) = forum();
    journal.add(CAROL, &delete(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[CAROL]);
    let hash = hash_of(&journal, post);
    assert!(!has_body(&store, hash));
    assert!(
        !has_kept(&store, hash),
        "the author chose to delete: no copy"
    );
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
}

#[test]
fn a_prune_drops_the_body_for_others() {
    let (mut journal, _, post) = forum();
    journal.add(ALICE, &prune(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[BOB]);
    let hash = hash_of(&journal, post);
    assert!(!has_body(&store, hash));
    assert!(!has_kept(&store, hash));
}

#[test]
fn the_author_keeps_their_pruned_words() {
    let (mut journal, _, post) = forum();
    journal.add(ALICE, &prune(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[CAROL]);
    let hash = hash_of(&journal, post);
    assert!(!has_body(&store, hash), "not served to peers");
    assert_eq!(
        store.kept_body(&hash).unwrap(),
        journal.bodies.get(&hash).cloned()
    );
    drop(store);
    assert!(has_kept(&reopen_as(&journal, &dir, &[CAROL]), hash));
}

#[test]
fn deleting_your_own_pruned_post_drops_your_copy() {
    let (mut journal, _, post) = forum();
    let pruned = journal.add(ALICE, &prune(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_all(&journal, &dir, &[CAROL]);
    let hash = hash_of(&journal, post);
    assert!(has_kept(&store, hash));

    let gone = journal.add(CAROL, &delete(post), &[pruned]);
    store
        .add_entry(entry(&journal, gone), &journal.identities)
        .unwrap();
    assert!(!has_kept(&store, hash));
}

#[test]
fn a_hidden_body_stays() {
    let (mut journal, _, post) = forum();
    journal.add(ALICE, &hide(post, true), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[]);
    assert!(has_body(&store, hash_of(&journal, post)));
}

#[test]
fn a_prune_drops_every_edit_too() {
    let (mut journal, _, post) = forum();
    let fix = journal.add(CAROL, &edit(post), &[post]);
    journal.add(ALICE, &prune(post), &[fix]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[]);
    assert!(!has_body(&store, hash_of(&journal, post)));
    assert!(!has_body(&store, hash_of(&journal, fix)));
}

#[test]
fn removed_bodies_are_not_taken_in_again() {
    let (mut journal, _, post) = forum();
    let gone = journal.add(CAROL, &delete(post), &[post]);
    let hash = hash_of(&journal, post);
    let body = journal.bodies[&hash].clone();
    journal.drop_body(post);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_all(&journal, &dir, &[]);
    assert!(store.state().accepted.contains_key(&gone));

    let verdict = store.add_body(&body, &journal.identities).unwrap();
    assert_eq!(verdict, BodyVerdict::Unwanted);
    assert!(!has_body(&store, hash));
}

#[test]
fn a_copied_body_hash_cannot_remove_honest_words() {
    let (mut journal, _, post) = forum();
    // Bob copies Carol's body hash into his own post, then deletes it.
    let mut copy = entry(&journal, post).envelope.clone();
    let key = BOB.device(40);
    copy.author = Some(BOB.id());
    copy.signer = key.public_key();
    copy.seq = 0;
    copy.prev = None;
    let copy = sign_envelope(copy, &key).unwrap();
    let copy_id = copy.id;
    journal.entries.push(copy);
    journal.add(BOB, &delete(copy_id), &[copy_id]);

    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir, &[]);
    assert!(store.state().accepted.contains_key(&copy_id));
    assert!(
        has_body(&store, hash_of(&journal, post)),
        "Carol's words stay"
    );
}

#[test]
fn removal_survives_a_restart() {
    let (mut journal, _, post) = forum();
    journal.add(ALICE, &prune(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    drop(store_with_all(&journal, &dir, &[]));
    let store = reopen_as(&journal, &dir, &[]);
    assert!(!has_body(&store, hash_of(&journal, post)));
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
}
