// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::identity::shuffled;
use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::{Identities, JournalState, PostRights};
use journal_core::{Id, JournalError, SignedEnvelope, sign_envelope};
use journal_store::{BodyVerdict, Caps, JournalStore, StoreError, Verdict};

/// Alice makes a topic and Carol joins. Returns (journal, topic, Carol's admit).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

/// A forum with a post, a comment, and a star.
fn busy_forum() -> Journal {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    journal.add(ALICE, &star(post, true), &[reply]);
    journal
}

fn folder(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("journal")
}

fn entry(journal: &Journal, id: Id) -> &SignedEnvelope {
    journal.entries.iter().find(|e| e.id == id).unwrap()
}

fn body_of(journal: &Journal, id: Id) -> Option<Vec<u8>> {
    let hash = entry(journal, id).envelope.body_hash?;
    journal.bodies.get(&hash).cloned()
}

/// A new store holding only the genesis, run by nobody in the journal.
fn start(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    start_as(journal, dir, &[])
}

/// A new store run by these people.
fn start_as(journal: &Journal, dir: &tempfile::TempDir, owners: &[Person]) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = body_of(journal, genesis.id).unwrap();
    let owners = owner_ids(owners);
    JournalStore::create(&folder(dir), genesis, &body, &journal.identities, &owners).unwrap()
}

fn owner_ids(owners: &[Person]) -> BTreeSet<Id> {
    owners.iter().map(|p| p.id()).collect()
}

fn reopen(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    reopen_as(journal, dir, &[])
}

fn reopen_as(journal: &Journal, dir: &tempfile::TempDir, owners: &[Person]) -> JournalStore {
    let owners = owner_ids(owners);
    JournalStore::open(&folder(dir), &journal.id(), &journal.identities, &owners).unwrap()
}

/// Give the store one entry, then its body.
fn give(store: &mut JournalStore, journal: &Journal, id: Id) -> Verdict {
    let verdict = store
        .add_entry(entry(journal, id), &journal.identities)
        .unwrap();
    if let Some(body) = body_of(journal, id) {
        store.add_body(&body, &journal.identities).unwrap();
    }
    verdict
}

fn give_all(store: &mut JournalStore, journal: &Journal) {
    for e in &journal.entries[1..] {
        give(store, journal, e.id);
    }
}

/// The verdicts that matter. The store drops entries rejected for their
/// envelope, so its `rejected` list is shorter than a full build's.
fn assert_same_verdicts(got: &JournalState, want: &JournalState) {
    assert_eq!(got.accepted, want.accepted);
    assert_eq!(got.links, want.links);
    assert_eq!(got.not_placed, want.not_placed);
    assert_eq!(got.forks, want.forks);
}

#[test]
fn entries_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let journal = busy_forum();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
    drop(store);

    let store = reopen(&journal, &dir);
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
    let mut placed: Vec<Id> = store.placed().iter().map(|e| e.id).collect();
    let mut all: Vec<Id> = journal.entries.iter().map(|e| e.id).collect();
    placed.sort();
    all.sort();
    assert_eq!(placed, all);
    assert!(store.waiting().is_empty());
}

#[test]
fn any_arrival_order_gives_the_same_state() {
    let journal = busy_forum();
    let want = journal.build();
    let rest = &journal.entries[1..];
    for seed in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let mut store = start(&journal, &dir);
        let order = shuffled(rest, seed);
        // Envelopes first, then bodies newest first, as sync does (SPEC §14.3).
        for e in &order {
            store.add_entry(e, &journal.identities).unwrap();
        }
        for e in rest.iter().rev() {
            if let Some(body) = body_of(&journal, e.id) {
                store.add_body(&body, &journal.identities).unwrap();
            }
        }
        common::same::assert_same_meaning(store.state(), &want, &format!("seed {seed}"));
        assert!(store.waiting().is_empty(), "seed {seed}");
    }
}

#[test]
fn a_restart_part_way_changes_nothing() {
    let journal = busy_forum();
    let rest = &journal.entries[1..];
    let order = shuffled(rest, 7);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for e in &order[..3] {
        store.add_entry(e, &journal.identities).unwrap();
    }
    drop(store);
    let mut store = reopen(&journal, &dir);
    for e in &order[3..] {
        store.add_entry(e, &journal.identities).unwrap();
    }
    for e in rest {
        if let Some(body) = body_of(&journal, e.id) {
            store.add_body(&body, &journal.identities).unwrap();
        }
    }
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
}

#[test]
fn a_comment_before_its_post_waits_across_a_restart() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for id in [journal.entries[1].id, journal.entries[2].id, carol] {
        give(&mut store, &journal, id);
    }

    assert_eq!(give(&mut store, &journal, reply), Verdict::Waiting);
    drop(store);
    let mut store = reopen(&journal, &dir);
    assert_eq!(store.waiting().len(), 1);

    assert_eq!(give(&mut store, &journal, post), Verdict::Waiting);
    assert!(
        store.state().accepted.contains_key(&post),
        "placed once its body came"
    );
    assert!(store.state().accepted.contains_key(&reply));
    assert!(store.waiting().is_empty());
}

#[test]
fn a_missing_body_waits_until_it_comes() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for e in &journal.entries[1..4] {
        give(&mut store, &journal, e.id);
    }
    let verdict = store
        .add_entry(entry(&journal, post), &journal.identities)
        .unwrap();
    assert_eq!(verdict, Verdict::Waiting);

    let body = body_of(&journal, post).unwrap();
    let kept = store.add_body(&body, &journal.identities).unwrap();
    assert_eq!(kept, BodyVerdict::Kept);
    assert!(store.state().accepted.contains_key(&post));
    assert_eq!(store.placed().last().unwrap().id, post);
}

#[test]
fn strangers_are_refused_and_logged() {
    let (mut journal, topic, _) = forum();
    let spam = journal.add(DAVE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);

    assert!(!store.placed().iter().any(|e| e.id == spam));
    assert_eq!(store.refused().len(), 1);
    assert_eq!(store.refused()[0].id, spam);
    let hash = entry(&journal, spam).envelope.body_hash.unwrap();
    assert_eq!(store.body(&hash).unwrap(), None, "its body is dropped");
    assert_same_verdicts(store.state(), &journal.build());

    drop(store);
    let store = reopen(&journal, &dir);
    assert_eq!(store.refused()[0].id, spam, "the log survives a restart");
}

#[test]
fn the_verdict_says_why() {
    let (mut journal, topic, _) = forum();
    let spam = journal.add(DAVE, &new_post(topic), &[topic]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for e in &journal.entries[1..4] {
        give(&mut store, &journal, e.id);
    }
    let verdict = store
        .add_entry(entry(&journal, spam), &journal.identities)
        .unwrap();
    assert_eq!(verdict, Verdict::Refused(JournalError::NotMember));
}

#[test]
fn the_refused_log_keeps_the_newest() {
    let (mut journal, topic, _) = forum();
    let spam: Vec<Id> = (0..3)
        .map(|_| journal.add(DAVE, &new_post(topic), &[topic]))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 100,
        refused: 2,
    };
    let mut store = start(&journal, &dir).with_caps(caps);
    give_all(&mut store, &journal);

    let kept: Vec<Id> = store.refused().iter().map(|e| e.id).collect();
    assert_eq!(kept, spam[1..]);
    drop(store);
    let store = reopen(&journal, &dir);
    let kept: Vec<Id> = store.refused().iter().map(|e| e.id).collect();
    assert_eq!(kept, spam[1..]);
}

#[test]
fn a_full_pending_file_drops_new_waiting_entries() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let first = journal.add(BOB, &comment(post), &[post]);
    let second = journal.add(ALICE, &comment(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 1,
        refused: 10,
    };
    let mut store = start(&journal, &dir).with_caps(caps);
    for e in &journal.entries[1..4] {
        give(&mut store, &journal, e.id);
    }

    assert_eq!(give(&mut store, &journal, first), Verdict::Waiting);
    assert_eq!(give(&mut store, &journal, second), Verdict::PendingFull);
    assert_eq!(
        store.waiting().len(),
        1,
        "the earlier one is not pushed out"
    );

    // The post waits for its body, but that never counts toward the cap.
    assert_eq!(give(&mut store, &journal, post), Verdict::Waiting);
    assert!(store.state().accepted.contains_key(&post));
    assert!(store.state().accepted.contains_key(&first));

    give(&mut store, &journal, second);
    assert!(
        store.state().accepted.contains_key(&second),
        "sync brings it again"
    );
    assert!(
        store.placed().iter().any(|e| e.id == second),
        "and it is saved"
    );
}

#[test]
fn entries_waiting_for_bodies_never_fill_pending() {
    let (mut journal, topic, carol) = forum();
    let posts: Vec<Id> = (0..5)
        .map(|_| journal.add(CAROL, &new_post(topic), &[carol]))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 1,
        refused: 10,
    };
    let mut store = start(&journal, &dir).with_caps(caps);
    for e in &journal.entries[1..4] {
        give(&mut store, &journal, e.id);
    }
    // Envelopes first, as sync sends them: all five wait for bodies.
    for post in &posts {
        let verdict = store.add_entry(entry(&journal, *post), &journal.identities);
        assert_eq!(verdict.unwrap(), Verdict::Waiting);
    }
    assert_eq!(store.waiting().len(), 5);
    for post in &posts {
        store
            .add_body(&body_of(&journal, *post).unwrap(), &journal.identities)
            .unwrap();
    }
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
}

#[test]
fn a_bad_body_is_kept_as_proof() {
    let (mut journal, topic, carol) = forum();
    let bad_words = Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ]);
    let post = journal.add_with_content(CAROL, &new_post(topic), &[carol], bad_words);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);

    assert!(
        store.placed().iter().any(|e| e.id == post),
        "kept in the journal file"
    );
    assert!(store.refused().is_empty());
    let hash = entry(&journal, post).envelope.body_hash.unwrap();
    assert!(
        store.body(&hash).unwrap().is_some(),
        "the body is the proof"
    );
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");

    drop(store);
    let store = reopen(&journal, &dir);
    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
    assert_eq!(store.state().bad_bodies.len(), 1);
}

#[test]
fn a_rejected_entry_cannot_drop_an_honest_body() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    // Dave copies Carol's body hash into his own entry, which is refused.
    let mut copy = entry(&journal, post).envelope.clone();
    let key = DAVE.device(1);
    copy.author = Some(DAVE.id());
    copy.signer = key.public_key();
    copy.seq = 0;
    copy.prev = None;
    let copy = sign_envelope(copy, &key).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);
    let verdict = store.add_entry(&copy, &journal.identities).unwrap();
    assert_eq!(verdict, Verdict::Refused(JournalError::NotMember));

    let hash = entry(&journal, post).envelope.body_hash.unwrap();
    assert!(store.body(&hash).unwrap().is_some(), "Carol's body stays");
}

#[test]
fn a_fork_keeps_both_entries_as_links() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let one = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    let other = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);

    common::same::assert_same_meaning(store.state(), &journal.build(), "store");
    for id in [one, other] {
        assert!(store.state().links.contains_key(&id));
        assert!(store.placed().iter().any(|e| e.id == id));
    }
}

#[test]
fn bodies_nobody_named_are_not_kept() {
    let journal = busy_forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let verdict = store
        .add_body(b"random bytes", &journal.identities)
        .unwrap();
    assert_eq!(verdict, BodyVerdict::Unwanted);
    assert_eq!(store.body(&Id::hash_of(b"random bytes")).unwrap(), None);
}

#[test]
fn the_same_entry_twice_is_known() {
    let journal = busy_forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    give_all(&mut store, &journal);
    let topic = journal.entries[1].id;
    assert_eq!(give(&mut store, &journal, topic), Verdict::Known);
    let genesis = journal.entries[0].id;
    assert_eq!(give(&mut store, &journal, genesis), Verdict::Known);
    assert_eq!(store.placed().len(), journal.entries.len());
}

#[test]
fn entries_from_another_journal_are_refused() {
    let journal = busy_forum();
    let mut other = Journal::with_knobs(knobs());
    let elsewhere = other.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    let result = store.add_entry(entry(&other, elsewhere), &journal.identities);
    assert_eq!(result.unwrap_err(), StoreError::WrongJournal);
}

#[test]
fn only_one_program_opens_a_journal() {
    let journal = busy_forum();
    let dir = tempfile::tempdir().unwrap();
    let store = start(&journal, &dir);
    let nobody = BTreeSet::new();
    let again = JournalStore::open(&folder(&dir), &journal.id(), &journal.identities, &nobody);
    assert_eq!(again.unwrap_err(), StoreError::Locked);
    drop(store);
    assert!(JournalStore::open(&folder(&dir), &journal.id(), &journal.identities, &nobody).is_ok());
}

#[test]
fn create_needs_the_founders_identity() {
    let journal = busy_forum();
    let dir = tempfile::tempdir().unwrap();
    let genesis = &journal.entries[0];
    let body = body_of(&journal, genesis.id).unwrap();
    let nobody = BTreeSet::new();
    let result = JournalStore::create(&folder(&dir), genesis, &body, &Identities::new(), &nobody);
    assert_eq!(
        result.unwrap_err(),
        StoreError::Journal(JournalError::FounderIdentityMissing)
    );
    assert!(!folder(&dir).exists(), "nothing is made");
}

#[test]
fn entries_wait_for_an_identity_log_then_recheck_places_them() {
    let (journal, _, carol) = forum();
    let mut without_carol = journal.identities.clone();
    without_carol.remove(&CAROL.id());
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for e in &journal.entries[1..] {
        store.add_entry(e, &without_carol).unwrap();
        if let Some(body) = body_of(&journal, e.id) {
            store.add_body(&body, &without_carol).unwrap();
        }
    }
    assert!(store.state().not_placed.contains(&carol));
    assert_eq!(store.waiting().len(), 1);

    store.recheck(&journal.identities).unwrap();
    assert!(store.state().accepted.contains_key(&carol));
    assert!(store.waiting().is_empty());
}
