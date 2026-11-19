// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::identity::shuffled;
use common::journal::*;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_store::{BodyVerdict, Caps, JournalStore, StoreError, Verdict};

/// Alice makes a topic, Carol joins and posts, Bob and Alice reply.
/// Returns (journal, post, replies).
fn forum() -> (Journal, Id, Vec<Id>) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let first = journal.add(BOB, &comment(post), &[post]);
    let second = journal.add(ALICE, &comment(post), &[post]);
    (journal, post, vec![first, second])
}

fn start(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    let genesis = &journal.entries[0];
    let hash = genesis.envelope.body_hash.unwrap();
    let nobody = BTreeSet::new();
    let folder = dir.path().join("journal");
    JournalStore::create(
        &folder,
        genesis,
        &journal.bodies[&hash],
        &journal.identities,
        &nobody,
    )
    .unwrap()
}

fn entries_of(journal: &Journal, ids: &[Id]) -> Vec<SignedEnvelope> {
    ids.iter()
        .map(|id| {
            journal
                .entries
                .iter()
                .find(|e| e.id == *id)
                .unwrap()
                .clone()
        })
        .collect()
}

fn bodies_of(journal: &Journal, entries: &[SignedEnvelope]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect()
}

#[test]
fn a_whole_journal_in_one_batch_matches_a_full_build() {
    let (journal, _, _) = forum();
    for seed in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let mut store = start(&journal, &dir);
        let rest = shuffled(&journal.entries[1..], seed);
        let bodies = bodies_of(&journal, &rest);
        let batch = store
            .add_batch(&rest, &bodies, &journal.identities)
            .unwrap();
        assert_eq!(store.state(), &journal.build(), "seed {seed}");
        assert!(batch.entries.iter().all(|v| *v == Verdict::Accepted));
        assert!(batch.bodies.iter().all(|v| *v == BodyVerdict::Kept));
        assert!(store.waiting().is_empty());
    }
}

#[test]
fn verdicts_come_back_in_order() {
    let (mut journal, post, _) = forum();
    let topic = journal.entries[1].id;
    let spam = journal.add(DAVE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let setup = journal.entries[1..4].to_vec();
    store
        .add_batch(&setup, &bodies_of(&journal, &setup), &journal.identities)
        .unwrap();

    let batch = entries_of(&journal, &[spam, post]);
    let result = store.add_batch(&batch, &[], &journal.identities).unwrap();
    assert_eq!(
        result.entries,
        vec![
            Verdict::Refused(journal_core::JournalError::NotMember),
            Verdict::Waiting
        ]
    );
}

#[test]
fn repeats_are_known() {
    let (journal, post, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let rest = journal.entries[1..].to_vec();
    store
        .add_batch(&rest, &bodies_of(&journal, &rest), &journal.identities)
        .unwrap();

    let twice = entries_of(&journal, &[post, post]);
    let batch = store.add_batch(&twice, &[], &journal.identities).unwrap();
    assert_eq!(batch.entries, vec![Verdict::Known, Verdict::Known]);
}

#[test]
fn one_wrong_entry_refuses_the_whole_batch() {
    let (journal, post, _) = forum();
    // Different knobs, so a different genesis and journal ID.
    let mut other = Journal::with_knobs(knobs());
    let elsewhere = other.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);

    let mut batch = entries_of(&journal, &[post]);
    batch.extend(entries_of(&other, &[elsewhere]));
    let result = store.add_batch(&batch, &[], &journal.identities);
    assert_eq!(result.unwrap_err(), StoreError::WrongJournal);
    assert!(store.waiting().is_empty(), "nothing was taken");
    assert_eq!(store.placed().len(), 1);
}

#[test]
fn a_full_pending_file_drops_the_newest_orphans() {
    let (journal, _, replies) = forum();
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 1,
        refused: 10,
    };
    let mut store = start(&journal, &dir).with_caps(caps);
    let orphans = entries_of(&journal, &replies);
    let batch = store.add_batch(&orphans, &[], &journal.identities).unwrap();
    assert_eq!(batch.entries, vec![Verdict::Waiting, Verdict::PendingFull]);
    assert_eq!(store.waiting().len(), 1);
}

#[test]
fn entries_placed_in_the_same_batch_never_count_as_orphans() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 0,
        refused: 10,
    };
    let mut store = start(&journal, &dir).with_caps(caps);
    // Children first: alone they would be orphans, but their parents come too.
    let mut rest = journal.entries[1..].to_vec();
    rest.reverse();
    let bodies = bodies_of(&journal, &rest);
    let batch = store
        .add_batch(&rest, &bodies, &journal.identities)
        .unwrap();
    assert!(!batch.entries.contains(&Verdict::PendingFull));
    assert_eq!(store.state(), &journal.build());
}

#[test]
fn unwanted_bodies_in_a_batch_are_not_kept() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let junk = b"nobody asked for this".to_vec();
    let batch = store
        .add_batch(&[], std::slice::from_ref(&junk), &journal.identities)
        .unwrap();
    assert_eq!(batch.bodies, vec![BodyVerdict::Unwanted]);
    assert_eq!(store.body(&Id::hash_of(&junk)).unwrap(), None);
}

#[test]
fn a_new_entry_twice_in_one_batch_is_judged_once() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let topic = journal.entries[1].clone();
    let bodies = bodies_of(&journal, std::slice::from_ref(&topic));
    let twice = vec![topic.clone(), topic];
    let batch = store
        .add_batch(&twice, &bodies, &journal.identities)
        .unwrap();
    assert_eq!(batch.entries, vec![Verdict::Accepted, Verdict::Known]);
    assert_eq!(store.placed().len(), 2, "genesis and the topic, once");
}
