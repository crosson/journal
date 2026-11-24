// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Profile words kept next to identity logs: only the latest, only if
//! it checks out (SPEC §13.7).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::fs;

use common::journal::*;
use journal_core::Id;
use journal_store::{IdentityStore, ProfileTaken};

fn store_with(log: &[journal_core::SignedEnvelope]) -> (tempfile::TempDir, IdentityStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = IdentityStore::open(&dir.path().join("identities")).unwrap();
    store.add_many(log).unwrap();
    (dir, store)
}

fn name_of(store: &IdentityStore) -> Option<String> {
    store.profile(&ALICE.id()).unwrap()?.display_name
}

#[test]
fn the_latest_profile_is_kept_and_read_back() {
    let (log, bodies) = ALICE.log_with_profiles(&["Al", "Alice"]);
    let (_dir, store) = store_with(&log);
    assert_eq!(name_of(&store), None, "no body yet");
    assert_eq!(
        store.add_profile(&ALICE.id(), &bodies[0]).unwrap(),
        ProfileTaken::Old
    );
    assert_eq!(
        store.add_profile(&ALICE.id(), &bodies[1]).unwrap(),
        ProfileTaken::Kept
    );
    assert_eq!(name_of(&store), Some("Alice".to_string()));
    assert_eq!(
        store.profile_body(&ALICE.id()).unwrap(),
        Some(bodies[1].clone())
    );
    assert_eq!(store.profiles().unwrap().len(), 1);
}

#[test]
fn a_body_no_profile_names_is_refused() {
    let (log, _) = ALICE.log_with_profiles(&["Alice"]);
    let (_dir, store) = store_with(&log);
    let (_, bob_bodies) = BOB.log_with_profiles(&["Bob"]);
    let taken = store.add_profile(&ALICE.id(), &bob_bodies[0]).unwrap();
    assert_eq!(taken, ProfileTaken::NotInLog);
    assert_eq!(name_of(&store), None);
}

#[test]
fn a_newer_profile_makes_the_old_words_go_away() {
    let (first_log, bodies) = ALICE.log_with_profiles(&["Al"]);
    let (_dir, store) = store_with(&first_log);
    store.add_profile(&ALICE.id(), &bodies[0]).unwrap();
    assert_eq!(name_of(&store), Some("Al".to_string()));
    let (log, bodies) = ALICE.log_with_profiles(&["Al", "Alice"]);
    store.add_many(&log).unwrap();
    assert_eq!(name_of(&store), None, "the old name is not shown");
    assert_eq!(store.profile_body(&ALICE.id()).unwrap(), None);
    store.add_profile(&ALICE.id(), &bodies[1]).unwrap();
    assert_eq!(name_of(&store), Some("Alice".to_string()));
}

#[test]
fn bad_words_are_not_kept() {
    let (log, bodies) = ALICE.log_with_profiles(&["two\nlines"]);
    let (_dir, store) = store_with(&log);
    let taken = store.add_profile(&ALICE.id(), &bodies[0]).unwrap();
    assert_eq!(taken, ProfileTaken::BadWords);
    assert_eq!(name_of(&store), None);
}

#[test]
fn a_tampered_file_is_not_read() {
    let (log, bodies) = ALICE.log_with_profiles(&["Alice"]);
    let (dir, store) = store_with(&log);
    store.add_profile(&ALICE.id(), &bodies[0]).unwrap();
    let path = dir
        .path()
        .join("identities")
        .join(format!("{}.profile", hex(&ALICE.id())));
    fs::write(&path, b"someone else's words").unwrap();
    assert_eq!(name_of(&store), None);
    fs::write(&path, vec![b'x'; 10_000]).unwrap();
    assert_eq!(name_of(&store), None);
}

fn hex(id: &Id) -> String {
    id.to_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
