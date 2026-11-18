// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::JournalError;
use journal_core::journal::{Admission, JournalState};

fn is_member(state: &JournalState, who: Person) -> bool {
    state.current().is_member(&who.id())
}

/// Alice invites Carol with invite 1. Returns (invite, admit).
fn carol_joins(journal: &mut Journal) -> (journal_core::Id, journal_core::Id) {
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let admit = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (invite, admit)
}

#[test]
fn founder_and_genesis_admins_are_members() {
    let state = assert_same_in_any_order(&Journal::new());
    let members = state.current().members;
    assert_eq!(members.len(), 2);
    assert!(is_member(&state, ALICE) && is_member(&state, BOB));
    assert!(
        members
            .iter()
            .all(|m| m.admit.is_none() && m.invite.is_none())
    );
}

#[test]
fn invited_person_joins() {
    let mut journal = Journal::new();
    let (invite, admit) = carol_joins(&mut journal);
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    let carol = now.member(&CAROL.id()).unwrap();
    assert_eq!(
        carol.invite,
        Some(invite),
        "invite tree: Carol came through this invite"
    );
    assert_eq!(carol.admit, Some(admit));
    assert!(state.rejected.is_empty());
}

#[test]
fn a_copied_invite_proof_does_not_work() {
    // Mallory sees Dave's admit and copies its invite proof into her own.
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let daves_proof = admit_with(journal.id(), invite, 1, DAVE);
    let mallory = journal.add(MALLORY, &daves_proof, &[invite]);
    let dave = journal.add(DAVE, &daves_proof, &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, mallory),
        Some(JournalError::BadInviteSig)
    );
    assert!(state.accepted.contains_key(&dave));
    assert!(is_member(&state, DAVE) && !is_member(&state, MALLORY));
}

#[test]
fn a_wrong_secret_does_not_work() {
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let guess = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 2, CAROL),
        &[invite],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, guess),
        Some(JournalError::BadInviteSig)
    );
}

#[test]
fn the_invite_must_be_in_the_admits_past() {
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let blind = journal.add_on_genesis(CAROL, &admit_with(journal.id(), invite, 1, CAROL));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, blind),
        Some(JournalError::UnknownInvite)
    );
}

#[test]
fn single_use_invite_is_used_up() {
    let mut journal = Journal::new();
    let (_, admit) = carol_joins(&mut journal);
    let invite = journal.entries[1].id;
    let late = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[admit]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, late),
        Some(JournalError::InviteUsedUp)
    );
}

#[test]
fn two_admits_at_the_same_moment_both_get_in() {
    // Accepted leak (SPEC §6.6): only people holding the secret can cause it.
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert!(is_member(&state, CAROL) && is_member(&state, DAVE));
}

#[test]
fn multi_use_invite() {
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 2));
    let first = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let second = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[first]);
    let third = journal.add(
        MALLORY,
        &admit_with(journal.id(), invite, 1, MALLORY),
        &[second],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(is_member(&state, CAROL) && is_member(&state, DAVE));
    assert_eq!(
        rejected_error(&state, third),
        Some(JournalError::InviteUsedUp)
    );
}

#[test]
fn quota_counts_seats_not_invites() {
    let mut journal = Journal::without_probation();
    let (_, carol) = carol_joins(&mut journal);
    // Carol's quota is 5 seats.
    let too_big = journal.add(CAROL, &new_invite(2, 6), &[carol]);
    let three = journal.add(CAROL, &new_invite(3, 3), &[carol]);
    let three_more = journal.add(CAROL, &new_invite(4, 3), &[three]);
    let two_more = journal.add(CAROL, &new_invite(5, 2), &[three]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, too_big),
        Some(JournalError::OverQuota)
    );
    assert!(state.accepted.contains_key(&three));
    assert_eq!(
        rejected_error(&state, three_more),
        Some(JournalError::OverQuota)
    );
    assert!(state.accepted.contains_key(&two_more));
}

#[test]
fn admins_have_no_quota() {
    let mut journal = Journal::new();
    let big = journal.add_on_genesis(ALICE, &new_invite(1, 65_535));
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&big));
}

#[test]
fn only_members_invite() {
    let mut journal = Journal::new();
    let stranger = journal.add_on_genesis(CAROL, &new_invite(1, 1));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, stranger),
        Some(JournalError::NotMember)
    );
}

#[test]
fn members_cannot_join_again() {
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let bob = journal.add(BOB, &admit_with(journal.id(), invite, 1, BOB), &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, bob),
        Some(JournalError::AlreadyMember)
    );
}

#[test]
fn invite_mode_takes_no_join_requests() {
    let mut journal = Journal::new();
    let request = journal.add_on_genesis(CAROL, &join_request());
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, request),
        Some(JournalError::NotJoinable)
    );
}

#[test]
fn open_mode_lets_anyone_join() {
    let mut journal = Journal::with_knobs(knobs_with_admission(Admission::Open));
    journal.add_on_genesis(CAROL, &join_request());
    let state = assert_same_in_any_order(&journal);
    assert!(is_member(&state, CAROL));
}

#[test]
fn approval_mode_waits_for_a_mod() {
    let mut journal = Journal::with_knobs(knobs_with_admission(Admission::Approval));
    let carol = journal.add_on_genesis(CAROL, &join_request());
    let dave = journal.add_on_genesis(DAVE, &join_request());
    journal.add(BOB, &approve(carol), &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&dave),
        "the request itself is valid"
    );
    assert!(is_member(&state, CAROL));
    assert!(!is_member(&state, DAVE), "still waiting for approval");
}

#[test]
fn approvals_need_an_admin_and_a_target() {
    let mut journal = Journal::with_knobs(knobs_with_admission(Admission::Approval));
    let request = journal.add_on_genesis(CAROL, &join_request());
    let self_approve = journal.add(CAROL, &approve(request), &[request]);
    let blind = journal.add_on_genesis(ALICE, &approve(request));
    let nothing = journal.add_on_genesis(ALICE, &approve(DAVE.id()));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, self_approve),
        Some(JournalError::NotAdmin)
    );
    assert_eq!(
        rejected_error(&state, blind),
        Some(JournalError::UnknownTarget)
    );
    assert_eq!(
        rejected_error(&state, nothing),
        Some(JournalError::UnknownTarget)
    );
    assert!(!is_member(&state, CAROL));
}

#[test]
fn invites_work_in_every_mode() {
    for mode in [Admission::Open, Admission::Approval, Admission::Invite] {
        let mut journal = Journal::with_knobs(knobs_with_admission(mode));
        carol_joins(&mut journal);
        let state = assert_same_in_any_order(&journal);
        assert!(is_member(&state, CAROL), "{mode:?}");
    }
}

#[test]
fn probation_bar_is_set_when_you_join() {
    let mut journal = Journal::new();
    let (invite, carol) = carol_joins(&mut journal);
    let raise = journal.add(ALICE, &set_probation(10), &[carol]);
    let invite2 = journal.add(ALICE, &new_invite(2, 1), &[raise, invite]);
    journal.add(
        DAVE,
        &admit_with(journal.id(), invite2, 2, DAVE),
        &[invite2],
    );
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    assert_eq!(
        now.member(&CAROL.id()).unwrap().bar,
        3,
        "Carol keeps her bar"
    );
    assert_eq!(
        now.member(&DAVE.id()).unwrap().bar,
        10,
        "Dave joined after the change"
    );
}
