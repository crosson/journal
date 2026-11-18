// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_core::cbor::Value;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, IdentityState, JournalScope, LogStatus,
    build_identity,
};
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{
    Body, Envelope, Id, IdentityError, PublicKey, SecretKey, Seed, SignedEnvelope, next_root_hash,
    root_key, sign_envelope,
};

const TS: u64 = 1_700_000_000_000;

fn seed() -> Seed {
    Seed::from_bytes([7u8; 32])
}

fn root(n: u32) -> SecretKey {
    root_key(&seed(), 0, n)
}

fn commitment(n: u32) -> Id {
    next_root_hash(&root(n).public_key())
}

/// Builds an identity log one entry at a time, like an honest client would.
struct Log {
    entries: Vec<SignedEnvelope>,
}

impl Log {
    fn new() -> Log {
        let inception = IdentityFacts::Inception {
            root_pub: root(0).public_key(),
            next_root_hash: commitment(1),
        };
        let entry = sign(&root(0), &inception, None, None, 0, TS);
        Log {
            entries: vec![entry],
        }
    }

    fn id(&self) -> Id {
        self.entries[0].id
    }

    fn head(&self) -> &SignedEnvelope {
        self.entries.last().unwrap()
    }

    /// Make the next entry on the line, without adding it.
    fn next(&self, key: &SecretKey, facts: &IdentityFacts) -> SignedEnvelope {
        let head = self.head();
        let seq = head.envelope.seq + 1;
        let ts = head.envelope.ts + 1000;
        sign(key, facts, Some(self.id()), Some(head.id), seq, ts)
    }

    fn push(&mut self, key: &SecretKey, facts: &IdentityFacts) -> Id {
        let entry = self.next(key, facts);
        let id = entry.id;
        self.entries.push(entry);
        id
    }

    fn build(&self) -> IdentityState {
        build_identity(&self.id(), &self.entries).unwrap()
    }
}

fn sign(
    key: &SecretKey,
    facts: &IdentityFacts,
    identity: Option<Id>,
    prev: Option<Id>,
    seq: u64,
    ts: u64,
) -> SignedEnvelope {
    let body = Body {
        nonce: [1; 16],
        content: Value::Map(vec![(Value::Uint(0), Value::Text("name".to_string()))]),
    };
    let has_body = facts.has_body();
    let envelope = Envelope {
        version: ENVELOPE_V1,
        log: identity,
        entry_type: facts.entry_type().to_string(),
        type_version: 1,
        author: identity,
        signer: key.public_key(),
        alg: SIG_ED25519,
        seq,
        prev,
        parents: prev.into_iter().collect(),
        ts,
        facts: facts.to_value(),
        body_hash: if has_body {
            Some(body.hash().unwrap())
        } else {
            None
        },
        body_len: if has_body {
            u32::try_from(body.encode().unwrap().len()).unwrap()
        } else {
            0
        },
    };
    sign_envelope(envelope, key).unwrap()
}

fn cert_facts(device: u8) -> IdentityFacts {
    IdentityFacts::DeviceCert(DeviceCert {
        device_pub: SecretKey::from_bytes(&[device; 32]).public_key(),
        kind: DeviceKind::App,
        label: format!("device {device}"),
        journals: JournalScope::All,
        actions: vec![Action::Post, Action::Comment],
        expires: u64::MAX,
    })
}

fn revoke(cert: Id) -> IdentityFacts {
    IdentityFacts::DeviceRevoke {
        cert,
        cut: vec![Id::hash_of(b"last good post")],
    }
}

fn rotate_to(n: u32) -> IdentityFacts {
    IdentityFacts::Rotate {
        new_root_pub: root(n).public_key(),
        next_root_hash: commitment(n + 1),
    }
}

fn rejected_error(state: &IdentityState, id: Id) -> Option<IdentityError> {
    state
        .rejected
        .iter()
        .find(|(rejected, _)| *rejected == id)
        .map(|(_, error)| *error)
}

/// A simple fixed shuffle, so every run tests the same orders.
fn shuffled(entries: &[SignedEnvelope], seed: u64) -> Vec<SignedEnvelope> {
    let mut out = entries.to_vec();
    let mut x = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    for i in (1..out.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.swap(i, (x % (i as u64 + 1)) as usize);
    }
    out
}

/// Every order (and duplicates) must give exactly the same state.
fn assert_same_in_any_order(log: &Log) -> IdentityState {
    let want = log.build();
    let mut reversed = log.entries.clone();
    reversed.reverse();
    assert_eq!(build_identity(&log.id(), &reversed).unwrap(), want);
    for seed in 0..50 {
        let entries = shuffled(&log.entries, seed);
        assert_eq!(
            build_identity(&log.id(), &entries).unwrap(),
            want,
            "seed {seed}"
        );
    }
    let mut doubled = log.entries.clone();
    doubled.extend(shuffled(&log.entries, 99));
    assert_eq!(build_identity(&log.id(), &doubled).unwrap(), want);
    want
}

#[test]
fn inception_alone() {
    let log = Log::new();
    let state = assert_same_in_any_order(&log);
    assert_eq!(state.id, log.id());
    assert_eq!(state.root, root(0).public_key());
    assert_eq!(state.next_root_hash, commitment(1));
    assert_eq!(state.head, log.id());
    assert_eq!(state.status, LogStatus::Open);
    assert!(state.certs.is_empty() && state.rejected.is_empty());
}

#[test]
fn certs_revokes_and_profile() {
    let mut log = Log::new();
    let first = log.push(&root(0), &cert_facts(10));
    let second = log.push(&root(0), &cert_facts(11));
    let profile = log.push(&root(0), &IdentityFacts::Profile);
    log.push(&root(0), &revoke(first));
    let latest_profile = log.push(&root(0), &IdentityFacts::Profile);

    let state = assert_same_in_any_order(&log);
    assert_ne!(profile, latest_profile);
    assert_eq!(state.profile, Some(latest_profile));
    assert_eq!(state.certs.len(), 2);
    assert!(state.cert(&first).unwrap().revoked.is_some());
    assert!(state.cert(&second).unwrap().revoked.is_none());
    assert_eq!(state.head_seq, 5);
    assert!(state.rejected.is_empty() && state.not_placed.is_empty());
}

#[test]
fn rotation_moves_to_the_next_root() {
    let mut log = Log::new();
    let cert = log.push(&root(0), &cert_facts(10));
    log.push(&root(1), &rotate_to(1));
    log.push(&root(1), &cert_facts(11));
    log.push(&root(2), &rotate_to(2));
    log.push(&root(2), &revoke(cert));

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.root, root(2).public_key());
    assert_eq!(state.next_root_hash, commitment(3));
    assert_eq!(state.certs.len(), 2, "certs survive rotation");
    assert!(state.cert(&cert).unwrap().revoked.is_some());
    assert!(state.rejected.is_empty());
}

#[test]
fn old_root_cannot_sign_after_rotation() {
    let mut log = Log::new();
    log.push(&root(1), &rotate_to(1));
    let stale = log.push(&root(0), &cert_facts(10));
    let state = assert_same_in_any_order(&log);
    assert_eq!(
        rejected_error(&state, stale),
        Some(IdentityError::WrongSigner)
    );
    assert_eq!(state.head_seq, 1);
}

#[test]
fn bad_rotations_are_rejected() {
    let cases = [
        // Signed by the old root, not the new one.
        (root(0), rotate_to(1)),
        // A key that was never committed to.
        (root(2), rotate_to(2)),
        // Signed by one key while naming another.
        (root(2), rotate_to(1)),
    ];
    for (key, facts) in cases {
        let mut log = Log::new();
        let bad = log.push(&key, &facts);
        let state = assert_same_in_any_order(&log);
        assert_eq!(
            rejected_error(&state, bad),
            Some(IdentityError::WrongSigner)
        );
        assert_eq!(state.root, root(0).public_key());
    }
}

#[test]
fn other_entries_must_be_signed_by_the_current_root() {
    let mut log = Log::new();
    let bad = log.push(&root(1), &cert_facts(10));
    let state = log.build();
    assert_eq!(
        rejected_error(&state, bad),
        Some(IdentityError::WrongSigner)
    );
}

#[test]
fn retire_by_root_or_next_root_ends_the_log() {
    for key in [root(0), root(1)] {
        let mut log = Log::new();
        log.push(&root(0), &cert_facts(10));
        let cut = vec![Id::hash_of(b"last post")];
        log.push(&key, &IdentityFacts::Retire { cut: cut.clone() });
        let after = log.push(&root(0), &cert_facts(11));

        let state = assert_same_in_any_order(&log);
        assert_eq!(state.status, LogStatus::Retired { cut });
        assert_eq!(state.not_placed, vec![after]);
        assert_eq!(state.certs.len(), 1);
    }
}

#[test]
fn retire_by_other_key_is_rejected() {
    let mut log = Log::new();
    let bad = log.push(&root(2), &IdentityFacts::Retire { cut: Vec::new() });
    let state = log.build();
    assert_eq!(
        rejected_error(&state, bad),
        Some(IdentityError::WrongSigner)
    );
    assert_eq!(state.status, LogStatus::Open);
}

#[test]
fn revoke_needs_a_known_unrevoked_cert() {
    let mut log = Log::new();
    let cert = log.push(&root(0), &cert_facts(10));
    let unknown = log.push(&root(0), &revoke(Id::hash_of(b"no such cert")));
    let state = log.build();
    assert_eq!(
        rejected_error(&state, unknown),
        Some(IdentityError::UnknownCert)
    );

    let mut log = Log::new();
    let cert2 = log.push(&root(0), &cert_facts(10));
    log.push(&root(0), &revoke(cert2));
    let twice = log.push(&root(0), &revoke(cert2));
    let state = log.build();
    assert_eq!(
        rejected_error(&state, twice),
        Some(IdentityError::CertAlreadyRevoked)
    );
    assert_ne!(cert, Id::hash_of(b"no such cert"));
}

#[test]
fn a_gap_stops_the_line_and_later_entries_wait() {
    let mut log = Log::new();
    log.push(&root(0), &cert_facts(10));
    let missing = log.push(&root(0), &cert_facts(11));
    let after = log.push(&root(0), &cert_facts(12));
    let after2 = log.push(&root(0), &cert_facts(13));
    log.entries.retain(|entry| entry.id != missing);

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.head_seq, 1);
    let mut waiting = vec![after, after2];
    waiting.sort();
    assert_eq!(state.not_placed, waiting);
}

#[test]
fn two_valid_entries_in_one_slot_are_a_conflict() {
    let mut log = Log::new();
    let a = log.next(&root(0), &cert_facts(10));
    let b = log.next(&root(0), &cert_facts(11));
    log.entries.push(a.clone());
    log.entries.push(b.clone());

    let state = assert_same_in_any_order(&log);
    let mut ids = vec![a.id, b.id];
    ids.sort();
    assert_eq!(state.status, LogStatus::Conflict { seq: 1, ids });
    assert_eq!(state.head, log.id());
}

#[test]
fn entries_for_other_logs_are_rejected() {
    let mut log = Log::new();
    let other = Id::hash_of(b"someone else");
    let facts = cert_facts(10);
    let head = log.head().id;
    let wrong_log = sign(&root(0), &facts, Some(other), Some(head), 1, TS + 1);
    let mut wrong_author = log.next(&root(0), &facts);
    wrong_author.envelope.author = Some(other);
    let wrong_author = sign_envelope(wrong_author.envelope, &root(0)).unwrap();
    log.entries.push(wrong_log.clone());
    log.entries.push(wrong_author.clone());

    let state = log.build();
    assert_eq!(
        rejected_error(&state, wrong_log.id),
        Some(IdentityError::WrongLog)
    );
    assert_eq!(
        rejected_error(&state, wrong_author.id),
        Some(IdentityError::WrongAuthor)
    );
}

#[test]
fn wrong_seq_or_backward_time_is_rejected() {
    let mut log = Log::new();
    let head = log.head().id;
    let skip = sign(
        &root(0),
        &cert_facts(10),
        Some(log.id()),
        Some(head),
        2,
        TS + 1,
    );
    let back = sign(
        &root(0),
        &cert_facts(11),
        Some(log.id()),
        Some(head),
        1,
        TS - 1,
    );
    log.entries.push(skip.clone());
    log.entries.push(back.clone());

    let state = log.build();
    assert_eq!(
        rejected_error(&state, skip.id),
        Some(IdentityError::BadSequence)
    );
    assert_eq!(
        rejected_error(&state, back.id),
        Some(IdentityError::TimeWentBack)
    );
}

/// An inception can't name a log (the envelope refuses it), so a second
/// inception mixed in here is someone else's, and is rejected.
#[test]
fn second_inception_is_rejected() {
    let mut log = Log::new();
    let facts = IdentityFacts::Inception {
        root_pub: root(0).public_key(),
        next_root_hash: commitment(1),
    };
    let again = sign(&root(0), &facts, None, None, 0, TS + 5);
    log.entries.push(again.clone());
    let state = log.build();
    assert_eq!(state.head_seq, 0);
    assert_eq!(
        rejected_error(&state, again.id),
        Some(IdentityError::WrongLog)
    );
}

#[test]
fn missing_inception_is_an_error() {
    let log = Log::new();
    let other: PublicKey = root(5).public_key();
    assert_eq!(
        build_identity(&Id::hash_of(other.as_bytes()), &log.entries),
        Err(IdentityError::NoInception)
    );
    assert_eq!(
        build_identity(&log.id(), &[]),
        Err(IdentityError::NoInception)
    );
}

/// Pointing the identity ID at a normal entry is not an inception.
#[test]
fn non_inception_as_identity_is_an_error() {
    let mut log = Log::new();
    let cert = log.push(&root(0), &cert_facts(10));
    assert_eq!(
        build_identity(&cert, &log.entries),
        Err(IdentityError::NoInception)
    );
}
