// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::identity::*;
use journal_core::identity::{IdentityFacts, LogStatus, build_identity};
use journal_core::{Id, IdentityError, PublicKey, sign_envelope};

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
fn two_root_entries_in_one_slot_mean_root_copied() {
    let mut log = Log::new();
    let a = log.next(&root(0), &cert_facts(10));
    let b = log.next(&root(0), &cert_facts(11));
    log.entries.push(a.clone());
    log.entries.push(b.clone());

    let state = assert_same_in_any_order(&log);
    let mut ids = vec![a.id, b.id];
    ids.sort();
    assert_eq!(state.status, LogStatus::RootCopied { seq: 1, ids });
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
