// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::forum::*;
use common::identity::shuffled;
use common::journal::*;
use journal_core::journal::{Bodies, PostRights, build_journal, removal};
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
        common::same::assert_same_meaning(store.state(), &journal.build(), &format!("seed {seed}"));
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
    let _ready = (store.sync_items(), store.lacking_bodies());
    let orphans = entries_of(&journal, &replies);
    let batch = store.add_batch(&orphans, &[], &journal.identities).unwrap();
    assert_eq!(batch.entries, vec![Verdict::Waiting, Verdict::PendingFull]);
    assert_eq!(store.waiting().len(), 1);
    assert_sync_items_fresh(&store, "orphan dropped");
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
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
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

/// `sync_items` and `lacking_bodies` are kept between calls; they must
/// always match what the store holds.
fn assert_sync_items_fresh(store: &JournalStore, step: &str) {
    let mut want: Vec<(u64, Id)> = store
        .placed()
        .iter()
        .chain(store.waiting())
        .map(|e| (e.envelope.ts, e.id))
        .collect();
    want.sort_by_key(|(time, id)| (*time, *id.digest()));
    assert_eq!(store.sync_items().to_vec(), want, "{step}: sync items");

    let state = store.state();
    let all = state.everything();
    let lacking: BTreeSet<(Id, Id)> = store
        .placed()
        .iter()
        .chain(store.waiting())
        .filter_map(|e| e.envelope.body_hash.map(|hash| (e.id, hash)))
        .filter(|(id, hash)| !store.has_body(hash) && removal(state, id, &all).is_none())
        .collect();
    let kept: BTreeSet<(Id, Id)> = store.lacking_bodies().iter().copied().collect();
    assert_eq!(kept, lacking, "{step}: lacking bodies");
}

/// What the store keeps on disk: its entries and the bodies it holds.
fn on_disk(journal: &Journal, store: &JournalStore) -> (Vec<SignedEnvelope>, Bodies) {
    let kept: Vec<SignedEnvelope> = store
        .placed()
        .iter()
        .chain(store.waiting())
        .cloned()
        .collect();
    let mut bodies = Bodies::new();
    for hash in journal.bodies.keys() {
        if let Some(bytes) = store.body(hash).unwrap() {
            bodies.insert(*hash, bytes);
        }
    }
    (kept, bodies)
}

/// The store judges only what is new. After every batch it must mean the
/// same as a full check of what it keeps, and the same again when reopened.
#[test]
fn store_matches_a_full_check_after_every_batch() {
    let seeds = if cfg!(debug_assertions) { 0..3 } else { 0..40 };
    for seed in seeds {
        let journal = busy_forum(seed, 80);
        let dir = tempfile::tempdir().unwrap();
        let mut store = start(&journal, &dir);
        let mut dice = Dice(seed ^ 0xb0d1e5);
        let mut rest: Vec<SignedEnvelope> = journal.entries[1..].to_vec();
        for i in (1..rest.len()).rev() {
            rest.swap(i, dice.roll(i + 1));
        }
        let mut held: Vec<Vec<u8>> = bodies_of(&journal, &rest);
        let mut step = 0;
        while !rest.is_empty() {
            step += 1;
            let take = (1 + dice.roll(6)).min(rest.len());
            let batch: Vec<SignedEnvelope> = rest.drain(..take).collect();
            let mut bodies = Vec::new();
            for _ in 0..dice.roll(4) {
                if !held.is_empty() {
                    bodies.push(held.swap_remove(dice.roll(held.len())));
                }
            }
            let _ready = (store.sync_items(), store.lacking_bodies());
            let result = store
                .add_batch(&batch, &bodies, &journal.identities)
                .unwrap();
            assert_sync_items_fresh(&store, &format!("seed {seed} step {step}"));
            // Bodies nobody wanted yet come again later, as sync would.
            for (bytes, verdict) in bodies.into_iter().zip(result.bodies) {
                if verdict == BodyVerdict::Unwanted {
                    held.push(bytes);
                }
            }
            let (kept, have) = on_disk(&journal, &store);
            let full = build_journal(&journal.id(), &kept, &have, &journal.identities).unwrap();
            common::same::assert_same_meaning(
                store.state(),
                &full,
                &format!("seed {seed} step {step}"),
            );
        }
        // The last bodies come on their own, as sync sends them.
        let _ready = (store.sync_items(), store.lacking_bodies());
        store.add_batch(&[], &held, &journal.identities).unwrap();
        assert_sync_items_fresh(&store, &format!("seed {seed} last bodies"));
        let (kept, have) = on_disk(&journal, &store);
        let full = build_journal(&journal.id(), &kept, &have, &journal.identities).unwrap();
        drop(store);
        let folder = dir.path().join("journal");
        let again = JournalStore::open(
            &folder,
            &journal.id(),
            &journal.identities,
            &BTreeSet::new(),
        )
        .unwrap();
        common::same::assert_same_meaning(again.state(), &full, &format!("seed {seed} reopened"));
    }
}

/// Carol's comment is fine until a revoke of Dave arrives that never saw
/// his post: the post becomes void, so the comment on it now fails, and
/// Bob's post built on the comment now waits. Only placed entries stay in
/// the journal file (SPEC §13.7).
#[test]
fn entries_that_stop_being_placed_leave_the_journal_file() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let before_post = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    let dave_post = journal.add(DAVE, &new_post(topic), &[before_post]);
    let carol_reply = journal.add(CAROL, &comment(dave_post), &[dave_post]);
    let bob_post = journal.add(BOB, &new_post(topic), &[carol_reply]);
    let revoke = journal.add(ALICE, &revoke_member(DAVE, false), &[before_post]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let first: Vec<SignedEnvelope> = journal.entries[1..]
        .iter()
        .filter(|e| e.id != revoke)
        .cloned()
        .collect();
    store
        .add_batch(&first, &bodies_of(&journal, &first), &journal.identities)
        .unwrap();
    assert!(store.placed().iter().any(|e| e.id == carol_reply));
    assert!(store.placed().iter().any(|e| e.id == bob_post));

    let _ready = (store.sync_items(), store.lacking_bodies());
    let late = entries_of(&journal, &[revoke]);
    store
        .add_batch(&late, &bodies_of(&journal, &late), &journal.identities)
        .unwrap();
    assert_sync_items_fresh(&store, "after the revoke");
    let full = journal.build();
    assert!(full.rejected.iter().any(|(id, _)| *id == carol_reply));
    assert!(!store.placed().iter().any(|e| e.id == carol_reply));
    assert!(store.refused().iter().any(|e| e.id == carol_reply));
    assert!(store.envelope(&carol_reply).is_none(), "never served");
    assert!(!store.placed().iter().any(|e| e.id == bob_post));
    assert!(store.waiting().iter().any(|e| e.id == bob_post));

    let before = store.state().clone();
    drop(store);
    let again = JournalStore::open(
        &dir.path().join("journal"),
        &journal.id(),
        &journal.identities,
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(!again.placed().iter().any(|e| e.id == carol_reply));
    assert!(again.waiting().iter().any(|e| e.id == bob_post));
    common::same::assert_same_meaning(again.state(), &before, "reopened");
}

#[test]
fn known_entries_keep_the_sync_list() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let rest = journal.entries[1..].to_vec();
    store
        .add_batch(&rest, &bodies_of(&journal, &rest), &journal.identities)
        .unwrap();
    let ready = store.sync_items();
    store.add_batch(&rest, &[], &journal.identities).unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&ready, &store.sync_items()),
        "nothing new: the same list, not built again"
    );
}
