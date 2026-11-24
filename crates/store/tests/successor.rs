// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::journal::*;
use common::same::assert_same_meaning;
use journal_core::journal::{PostRights, SnapshotMember, SnapshotPart};
use journal_core::{Id, SignedEnvelope};
use journal_store::{JournalStore, StoreError};

/// Vol. 1: Alice makes a topic, Carol joins and posts, Alice replies.
/// Vol. 2 carries the topic, post, and reply. Returns (vol 1, vol 2).
fn volumes() -> (Journal, Journal) {
    let mut vol1 = Journal::without_probation();
    let topic = vol1.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = vol1.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = vol1.add(CAROL, &admit_with(vol1.id(), invite, 1, CAROL), &[invite]);
    let post = vol1.add(CAROL, &new_post(topic), &[carol]);
    let reply = vol1.add(ALICE, &comment(post), &[post]);
    let part = SnapshotPart {
        part: 1,
        of: 1,
        mods: Vec::new(),
        members: vec![SnapshotMember {
            identity: CAROL.id(),
            invited_by: Some(ALICE.id()),
            needs: None,
        }],
        pinned: Vec::new(),
        carried: vec![topic, post, reply],
    };
    let vol2 = vol1.successor(ALICE, &[ALICE.id()], &[reply], vec![part]);
    (vol1, vol2)
}

fn folder(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("journal")
}

fn owners() -> BTreeSet<Id> {
    BTreeSet::from([ALICE.id()])
}

/// The successor's own entries, and the old ones it carries.
fn own_and_carried(vol2: &Journal) -> (Vec<SignedEnvelope>, Vec<SignedEnvelope>) {
    vol2.entries[1..]
        .iter()
        .cloned()
        .partition(|e| e.envelope.log == Some(vol2.id()))
}

fn start(vol2: &Journal, dir: &tempfile::TempDir) -> Result<JournalStore, StoreError> {
    let genesis = &vol2.entries[0];
    let body = &vol2.bodies[&genesis.envelope.body_hash.unwrap()];
    let (own, _) = own_and_carried(vol2);
    JournalStore::create_successor(
        &folder(dir),
        genesis,
        body,
        &own,
        &vol2.identities,
        &owners(),
    )
}

fn bodies_of(journal: &Journal, entries: &[SignedEnvelope]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect()
}

#[test]
fn a_successor_starts_from_its_snapshot_then_takes_carried_entries() {
    let (_, vol2) = volumes();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&vol2, &dir).unwrap();
    let (_, carried) = own_and_carried(&vol2);
    let bodies = bodies_of(&vol2, &carried);
    store
        .add_batch(&carried, &bodies, &vol2.identities)
        .unwrap();
    let expected = vol2.build();
    assert_same_meaning(store.state(), &expected, "after carried");
    drop(store);
    let reopened = JournalStore::open(&folder(&dir), &vol2.id(), &vol2.identities, &owners());
    assert_same_meaning(reopened.unwrap().state(), &expected, "reopened");
}

#[test]
fn an_old_entry_the_snapshot_left_out_is_refused() {
    let (vol1, vol2) = volumes();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&vol2, &dir).unwrap();
    let admit = vol1
        .entries
        .iter()
        .find(|e| e.envelope.entry_type == "member.admit")
        .unwrap()
        .clone();
    let refused = store.add_batch(std::slice::from_ref(&admit), &[], &vol1.identities);
    assert!(matches!(refused, Err(StoreError::WrongJournal)));
    assert!(!store.knows(&admit.id));
}

#[test]
fn only_a_successor_starts_this_way() {
    let (vol1, _) = volumes();
    let dir = tempfile::tempdir().unwrap();
    let genesis = &vol1.entries[0];
    let body = &vol1.bodies[&genesis.envelope.body_hash.unwrap()];
    let refused = JournalStore::create_successor(
        &folder(&dir),
        genesis,
        body,
        &[],
        &vol1.identities,
        &owners(),
    );
    assert!(matches!(refused, Err(StoreError::NotASuccessor)));
    assert!(!folder(&dir).exists(), "no folder left behind");
}

#[test]
fn a_carried_entry_waits_for_its_authors_log() {
    let (_, vol2) = volumes();
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&vol2, &dir).unwrap();
    let (_, carried) = own_and_carried(&vol2);
    let bodies = bodies_of(&vol2, &carried);
    let mut without_carol = vol2.identities.clone();
    without_carol.remove(&CAROL.id());
    let batch = store.add_batch(&carried, &bodies, &without_carol).unwrap();
    let post = carried
        .iter()
        .position(|e| e.envelope.entry_type == "post.create")
        .unwrap();
    assert_eq!(batch.entries[post], journal_store::Verdict::Waiting);
    store.recheck(&vol2.identities).unwrap();
    assert_same_meaning(store.state(), &vol2.build(), "after her log");
}
