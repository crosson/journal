// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Refused entries are judged again when an identity log grows (SPEC §14.4).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::identity::shuffled;
use common::journal::*;
use journal_core::identity::{Action, DeviceKind, build_identity};
use journal_core::journal::{Identities, PostRights};
use journal_core::{Id, SecretKey, SignedEnvelope};
use journal_store::{Caps, JournalFile, JournalStore};

/// A journal where Alice posts and comments from a new browser, and Mallory,
/// a stranger, posts spam.
struct Case {
    journal: Journal,
    newer: Identities,
    post: Id,
    reply: Id,
    spam: Id,
}

fn case() -> Case {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let key = SecretKey::from_bytes(&[0x77; 32]);
    let post = journal.add_with_key(ALICE, &key, &new_post(topic), &[topic]);
    let reply = journal.add_with_key(ALICE, &key, &comment(post), &[post]);
    let spam = journal.add(MALLORY, &new_post(topic), &[topic]);
    let mut cert = ALICE.cert(DeviceKind::Web, &[Action::Post, Action::Comment]);
    cert.device_pub = key.public_key();
    let log = ALICE.log_plus(&[cert]);
    let mut newer = everyone();
    newer.insert(ALICE.id(), build_identity(&ALICE.id(), &log).unwrap());
    Case {
        journal,
        newer,
        post,
        reply,
        spam,
    }
}

fn start(journal: &Journal, dir: &Path) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let identities = everyone();
    JournalStore::create(dir, genesis, body, &identities, &BTreeSet::new()).unwrap()
}

fn open(journal: &Journal, dir: &Path, identities: &Identities) -> JournalStore {
    JournalStore::open(dir, &journal.id(), identities, &BTreeSet::new()).unwrap()
}

fn bodies(journal: &Journal) -> Vec<Vec<u8>> {
    journal.bodies.values().cloned().collect()
}

fn refused(store: &JournalStore) -> Vec<Id> {
    store.refused().iter().map(|e| e.id).collect()
}

fn accepted(store: &JournalStore, id: &Id) -> bool {
    store.state().accepted.contains_key(id)
}

/// The topic whole, then these entries one by one, with no bodies. All are
/// judged by the old log.
fn give(store: &mut JournalStore, journal: &Journal, entries: &[SignedEnvelope]) {
    let identities = &everyone();
    let topic = &journal.entries[1..2];
    let body = journal.bodies[&topic[0].envelope.body_hash.unwrap()].clone();
    store.add_batch(topic, &[body], identities).unwrap();
    for entry in entries {
        store.add_entry(entry, identities).unwrap();
    }
}

#[test]
fn a_newer_log_brings_back_what_it_allows() {
    let case = case();
    for seed in 0..8 {
        let dir = tempfile::tempdir().unwrap();
        let mut store = start(&case.journal, dir.path());
        let entries = shuffled(&case.journal.entries[1..], seed);
        give(&mut store, &case.journal, &entries);
        let all = bodies(&case.journal);
        store.add_batch(&[], &all, &everyone()).unwrap();
        assert!(!accepted(&store, &case.post));
        assert!(refused(&store).contains(&case.post));

        let before = store.sync_items();
        assert!(!before.iter().any(|(_, id)| *id == case.post));
        store.recheck(&case.newer).unwrap();
        // The list is kept between calls; the post must be back in it.
        let after = store.sync_items();
        assert!(after.iter().any(|(_, id)| *id == case.post));
        let held = store.placed().len() + store.waiting().len();
        assert_eq!(after.len(), held);
        store.add_batch(&[], &all, &case.newer).unwrap();
        for id in [&case.post, &case.reply] {
            assert!(accepted(&store, id), "order {seed}");
        }
        assert_eq!(refused(&store), [case.spam], "spam stays out");
        assert_eq!(store.state(), &case_state(&case));
        drop(store);
        let store = open(&case.journal, dir.path(), &case.newer);
        assert!(accepted(&store, &case.reply), "it was saved");
        assert_eq!(refused(&store), [case.spam]);
        assert!(store.waiting().is_empty());
    }
}

/// What a store that had the newer log from the start thinks.
fn case_state(case: &Case) -> journal_core::journal::JournalState {
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&case.journal, dir.path());
    store
        .add_batch(
            &case.journal.entries[1..],
            &bodies(&case.journal),
            &case.newer,
        )
        .unwrap();
    store.state().clone()
}

#[test]
fn a_log_that_grew_while_closed_counts_too() {
    let case = case();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&case.journal, dir.path());
    give(&mut store, &case.journal, &case.journal.entries[1..]);
    drop(store);
    let mut store = open(&case.journal, dir.path(), &case.newer);
    assert_eq!(refused(&store), [case.spam]);
    store
        .add_batch(&[], &bodies(&case.journal), &case.newer)
        .unwrap();
    assert!(accepted(&store, &case.post) && accepted(&store, &case.reply));
}

#[test]
fn what_is_still_wrong_stays_refused_once() {
    let case = case();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&case.journal, dir.path());
    give(&mut store, &case.journal, &case.journal.entries[1..]);
    let before = refused(&store);
    assert!(before.contains(&case.spam));
    for _ in 0..3 {
        store.recheck(&everyone()).unwrap();
        assert_eq!(refused(&store), before);
        assert!(store.envelope(&case.spam).is_none(), "never shared");
    }
    drop(store);
    let store = open(&case.journal, dir.path(), &everyone());
    assert_eq!(refused(&store), before);
    assert!(store.envelope(&case.spam).is_none());
}

/// A full pending file can't keep it out: it waits only for its body, and
/// those don't count (SPEC §13.7).
#[test]
fn a_full_pending_file_does_not_keep_it_out() {
    let case = case();
    let dir = tempfile::tempdir().unwrap();
    let caps = Caps {
        pending: 0,
        refused: 10,
    };
    let mut store = start(&case.journal, dir.path()).with_caps(caps);
    give(&mut store, &case.journal, &case.journal.entries[1..]);
    store.recheck(&case.newer).unwrap();
    assert!(store.waiting().iter().any(|e| e.id == case.post));
    assert_eq!(refused(&store), [case.spam]);
    drop(store);
    let store = open(&case.journal, dir.path(), &case.newer);
    assert!(store.waiting().iter().any(|e| e.id == case.post));
}

/// With nothing else to move, what came back still moves on disk.
#[test]
fn the_files_follow() {
    let case = case();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&case.journal, dir.path());
    give(&mut store, &case.journal, &case.journal.entries[1..3]);
    assert_eq!(refused(&store), [case.post]);
    store.recheck(&case.newer).unwrap();
    drop(store);
    let held = |file: &str| -> Vec<Id> {
        let read = JournalFile::open(&dir.path().join(file)).unwrap();
        read.entries.iter().map(|e| e.id).collect()
    };
    assert_eq!(held("pending.jrnl"), [case.post]);
    assert!(held("refused.jrnl").is_empty());
}
