// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Settling two or more entries in the same slot (SPEC §4.3).

mod common;

use common::identity::*;
use journal_core::identity::{IdentityFacts, LogStatus};
use journal_core::{Id, IdentityError, SignedEnvelope};

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids
}

/// Add entries that all claim the next slot.
fn add_same_slot(log: &mut Log, entries: &[SignedEnvelope]) {
    log.entries.extend_from_slice(entries);
}

/// The thief has root 0. The owner rotates to root 1 in the same slot.
#[test]
fn rotation_beats_an_old_root_entry() {
    let mut log = Log::new();
    log.push(&root(0), &cert_facts(10));
    let thief = log.next(&root(0), &cert_facts(66));
    let rotate = log.next(&root(1), &rotate_to(1));
    add_same_slot(&mut log, &[thief.clone(), rotate.clone()]);

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.status, LogStatus::Open);
    assert_eq!(state.head, rotate.id);
    assert_eq!(state.root, root(1).public_key());
    assert_eq!(
        rejected_error(&state, thief.id),
        Some(IdentityError::LostToRotation)
    );
    assert_eq!(state.certs.len(), 1, "the thief's cert never counts");
}

#[test]
fn rotation_beats_several_old_root_entries() {
    let mut log = Log::new();
    let thief_a = log.next(&root(0), &cert_facts(66));
    let thief_b = log.next(&root(0), &cert_facts(67));
    let rotate = log.next(&root(1), &rotate_to(1));
    add_same_slot(
        &mut log,
        &[thief_a.clone(), thief_b.clone(), rotate.clone()],
    );

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.status, LogStatus::Open);
    assert_eq!(state.head, rotate.id);
    for thief in [thief_a, thief_b] {
        assert_eq!(
            rejected_error(&state, thief.id),
            Some(IdentityError::LostToRotation)
        );
    }
}

/// Entries built on the losing entry go nowhere. The owner's line goes on.
#[test]
fn the_losing_branch_stays_off_the_line() {
    let mut log = Log::new();
    let thief = log.next(&root(0), &cert_facts(66));
    let rotate = log.next(&root(1), &rotate_to(1));
    log.entries.push(rotate);
    let owner_next = log.push(&root(1), &cert_facts(11));
    let ts = thief.envelope.ts + 1000;
    let thief_next = sign(
        &root(0),
        &cert_facts(67),
        Some(log.id()),
        Some(thief.id),
        2,
        ts,
    );
    log.entries.push(thief);
    log.entries.push(thief_next.clone());

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.head, owner_next);
    assert_eq!(state.not_placed, vec![thief_next.id]);
    assert_eq!(state.certs.len(), 1);
}

#[test]
fn retire_by_next_root_beats_an_old_root_entry() {
    let mut log = Log::new();
    let thief = log.next(&root(0), &cert_facts(66));
    let cut = vec![Id::hash_of(b"last good post")];
    let retire = log.next(&root(1), &IdentityFacts::Retire { cut: cut.clone() });
    add_same_slot(&mut log, &[thief.clone(), retire]);

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.status, LogStatus::Retired { cut });
    assert_eq!(
        rejected_error(&state, thief.id),
        Some(IdentityError::LostToRotation)
    );
}

/// A retire signed by the current root has no special power. With another
/// root-signed entry in its slot, the root key was copied.
#[test]
fn retire_by_current_root_does_not_win_a_slot() {
    let mut log = Log::new();
    let retire = log.next(&root(0), &IdentityFacts::Retire { cut: Vec::new() });
    let other = log.next(&root(0), &cert_facts(66));
    add_same_slot(&mut log, &[retire.clone(), other.clone()]);

    let state = assert_same_in_any_order(&log);
    let ids = sorted(vec![retire.id, other.id]);
    assert_eq!(state.status, LogStatus::RootCopied { seq: 1, ids });
}

/// Two rotations in one slot can only come from the seed. Freeze the identity.
#[test]
fn two_rotations_in_one_slot_are_disputed() {
    let mut log = Log::new();
    let rotate_a = log.next(&root(1), &rotate_to(1));
    let rotate_b = log.next(
        &root(1),
        &IdentityFacts::Rotate {
            new_root_pub: root(1).public_key(),
            next_root_hash: Id::hash_of(b"a different next key"),
        },
    );
    let thief = log.next(&root(0), &cert_facts(66));
    add_same_slot(
        &mut log,
        &[rotate_a.clone(), rotate_b.clone(), thief.clone()],
    );
    let after = log.push(&root(1), &cert_facts(11));

    let state = assert_same_in_any_order(&log);
    let ids = sorted(vec![rotate_a.id, rotate_b.id]);
    assert_eq!(state.status, LogStatus::Disputed { seq: 1, ids });
    assert_eq!(state.root, root(0).public_key(), "frozen before the slot");
    assert_eq!(
        rejected_error(&state, thief.id),
        Some(IdentityError::LostToRotation)
    );
    assert!(state.not_placed.contains(&after));
}

#[test]
fn rotation_and_next_root_retire_in_one_slot_are_disputed() {
    let mut log = Log::new();
    let rotate = log.next(&root(1), &rotate_to(1));
    let retire = log.next(&root(1), &IdentityFacts::Retire { cut: Vec::new() });
    add_same_slot(&mut log, &[rotate.clone(), retire.clone()]);

    let state = assert_same_in_any_order(&log);
    let ids = sorted(vec![rotate.id, retire.id]);
    assert_eq!(state.status, LogStatus::Disputed { seq: 1, ids });
}

/// The owner sees "root copied" and fixes it by rotating at that same slot.
#[test]
fn rotating_at_a_copied_slot_recovers() {
    let mut log = Log::new();
    log.push(&root(0), &cert_facts(10));
    let copy_a = log.next(&root(0), &cert_facts(66));
    let copy_b = log.next(&root(0), &cert_facts(67));
    add_same_slot(&mut log, &[copy_a.clone(), copy_b.clone()]);

    let before = log.build();
    let ids = sorted(vec![copy_a.id, copy_b.id]);
    assert_eq!(before.status, LogStatus::RootCopied { seq: 2, ids });

    let fixed = Log {
        entries: log.entries[..2].to_vec(),
    };
    let rotate = fixed.next(&root(1), &rotate_to(1));
    log.entries.push(rotate.clone());

    let after = assert_same_in_any_order(&log);
    assert_eq!(after.status, LogStatus::Open);
    assert_eq!(after.head, rotate.id);
    assert_eq!(after.root, root(1).public_key());
    for copy in [copy_a, copy_b] {
        assert_eq!(
            rejected_error(&after, copy.id),
            Some(IdentityError::LostToRotation)
        );
    }
}

/// A broken entry in a slot is rejected for its own reason and doesn't count.
#[test]
fn invalid_entries_do_not_take_part_in_a_slot() {
    let mut log = Log::new();
    let good = log.next(&root(0), &cert_facts(10));
    let bad = log.next(&root(0), &revoke(Id::hash_of(b"no such cert")));
    add_same_slot(&mut log, &[good.clone(), bad.clone()]);

    let state = assert_same_in_any_order(&log);
    assert_eq!(state.status, LogStatus::Open);
    assert_eq!(state.head, good.id);
    assert_eq!(
        rejected_error(&state, bad.id),
        Some(IdentityError::UnknownCert)
    );
}
