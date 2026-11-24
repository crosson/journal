// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use journal_core::cbor::Value;
use journal_core::identity::{IdentityFacts, build_identity};
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{
    Envelope, Id, SecretKey, Seed, SignedEnvelope, next_root_hash, root_key, sign_envelope,
};
use journal_store::{IdentityStore, StoreError};

fn root(person: u8, n: u32) -> SecretKey {
    root_key(&Seed::from_bytes([person; 32]), 0, n)
}

fn envelope(key: &SecretKey, facts: &IdentityFacts, log: Option<Id>, prev: Option<Id>) -> Envelope {
    Envelope {
        version: ENVELOPE_V1,
        log,
        entry_type: facts.entry_type().to_string(),
        type_version: 1,
        author: log,
        signer: key.public_key(),
        alg: SIG_ED25519,
        seq: u64::from(prev.is_some()),
        prev,
        parents: prev.into_iter().collect(),
        ts: 1_700_000_000_000 + u64::from(prev.is_some()),
        facts: facts.to_value(),
        body_hash: None,
        body_len: 0,
    }
}

fn inception(person: u8) -> IdentityFacts {
    IdentityFacts::Inception {
        root_pub: root(person, 0).public_key(),
        next_root_hash: next_root_hash(&root(person, 1).public_key()),
    }
}

/// A short, honest log for one person: inception, then a key rotation.
fn log_for(person: u8) -> Vec<SignedEnvelope> {
    let inception = inception(person);
    let first = sign_envelope(
        envelope(&root(person, 0), &inception, None, None),
        &root(person, 0),
    )
    .unwrap();
    let rotate = IdentityFacts::Rotate {
        new_root_pub: root(person, 1).public_key(),
        next_root_hash: next_root_hash(&root(person, 2).public_key()),
    };
    let second = sign_envelope(
        envelope(&root(person, 1), &rotate, Some(first.id), Some(first.id)),
        &root(person, 1),
    )
    .unwrap();
    vec![first, second]
}

fn store_in(dir: &tempfile::TempDir) -> IdentityStore {
    IdentityStore::open(&dir.path().join("identities")).unwrap()
}

#[test]
fn logs_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let alice = log_for(1);
    let store = store_in(&dir);
    for entry in &alice {
        assert!(store.add(entry).unwrap());
    }
    drop(store);
    assert_eq!(store_in(&dir).entries(&alice[0].id).unwrap(), alice);
}

#[test]
fn stored_logs_still_build() {
    let dir = tempfile::tempdir().unwrap();
    let alice = log_for(1);
    let store = store_in(&dir);
    for entry in &alice {
        store.add(entry).unwrap();
    }
    let id = alice[0].id;
    let state = build_identity(&id, &store.entries(&id).unwrap()).unwrap();
    assert_eq!(state.root, root(1, 1).public_key());
}

#[test]
fn each_person_gets_their_own_log() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let alice = log_for(1);
    let bob = log_for(2);
    // Mixed arrival order.
    for entry in [&bob[0], &alice[0], &alice[1], &bob[1]] {
        store.add(entry).unwrap();
    }
    assert_eq!(store.entries(&alice[0].id).unwrap(), alice);
    assert_eq!(store.entries(&bob[0].id).unwrap(), bob);
    let mut expected = vec![alice[0].id, bob[0].id];
    expected.sort();
    assert_eq!(store.identities().unwrap(), expected);
}

#[test]
fn adding_twice_keeps_one_copy() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let alice = log_for(1);
    assert!(store.add(&alice[0]).unwrap());
    assert!(!store.add(&alice[0]).unwrap());
    assert_eq!(store.entries(&alice[0].id).unwrap().len(), 1);
}

#[test]
fn unknown_identity_has_no_entries() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    assert!(store.entries(&Id::hash_of(b"nobody")).unwrap().is_empty());
    assert!(store.identities().unwrap().is_empty());
}

#[test]
fn journal_entries_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let key = root(1, 0);
    let mut post = envelope(&key, &inception(1), Some(Id::hash_of(b"a journal")), None);
    post.entry_type = "post.create".to_string();
    post.facts = Value::Map(vec![(Value::Uint(0), Value::Uint(1))]);
    let post = sign_envelope(post, &key).unwrap();
    assert_eq!(
        store.add(&post).unwrap_err(),
        StoreError::NotAnIdentityEntry
    );
    assert!(store.identities().unwrap().is_empty());
}

#[test]
fn stray_files_in_the_folder_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let alice = log_for(1);
    store.add(&alice[0]).unwrap();
    let folder = dir.path().join("identities");
    for name in ["notes.txt", "zz.jrnl", "abc.jrnl", "é1.jrnl"] {
        fs::write(folder.join(name), b"x").unwrap();
    }
    assert_eq!(store.identities().unwrap(), vec![alice[0].id]);
}

#[test]
fn many_entries_go_to_their_own_logs_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_in(&dir);
    let (alice, bob) = (log_for(1), log_for(2));
    assert!(store.add(&alice[0]).unwrap());
    let mut both: Vec<SignedEnvelope> = alice.iter().chain(&bob).cloned().collect();
    both.push(bob[0].clone());
    assert_eq!(store.add_many(&both).unwrap(), alice.len() - 1 + bob.len());
    assert_eq!(store.entries(&alice[0].id).unwrap(), alice);
    assert_eq!(store.entries(&bob[0].id).unwrap(), bob);
    assert_eq!(store.add_many(&both).unwrap(), 0);
}
