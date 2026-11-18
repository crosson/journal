// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::journal::{Admission, JournalState, ReasonCode};
use journal_core::{Id, JournalError};

fn is_member(state: &JournalState, who: Person) -> bool {
    state.current().is_member(&who.id())
}

/// `inviter` invites `who` with invite number `n`, after `after`. Returns the admit.
fn invite_in(journal: &mut Journal, inviter: Person, who: Person, n: u8, after: Id) -> Id {
    let invite = journal.add(inviter, &new_invite(n, 1), &[after]);
    journal.add(who, &admit_with(journal.id(), invite, n, who), &[invite])
}

fn invite_on_genesis(journal: &mut Journal, inviter: Person, who: Person, n: u8) -> Id {
    let genesis = journal.id();
    invite_in(journal, inviter, who, n, genesis)
}

#[test]
fn revoked_member_is_out() {
    let mut journal = Journal::new();
    let carol = invite_on_genesis(&mut journal, ALICE, CAROL, 1);
    let revoke = journal.add(ALICE, &revoke_member(CAROL, false), &[carol]);
    let late = journal.add(CAROL, &new_invite(2, 1), &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert!(!is_member(&state, CAROL));
    assert_eq!(rejected_error(&state, late), Some(JournalError::NotMember));
}

#[test]
fn only_admins_revoke() {
    let mut journal = Journal::new();
    let carol = invite_on_genesis(&mut journal, ALICE, CAROL, 1);
    let dave = invite_in(&mut journal, ALICE, DAVE, 2, carol);
    let attempt = journal.add(CAROL, &revoke_member(DAVE, false), &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotAdmin)
    );
    assert!(is_member(&state, DAVE));
}

#[test]
fn role_holders_cannot_be_revoked() {
    // Otherwise one admin key could knock out the others without a quorum.
    let mut journal = Journal::new();
    let attempt = journal.add_on_genesis(ALICE, &revoke_member(BOB, false));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::HoldsRole)
    );
    assert!(state.current().is_admin(&BOB.id()));
}

#[test]
fn revoke_needs_a_member_target() {
    let mut journal = Journal::new();
    let attempt = journal.add_on_genesis(ALICE, &revoke_member(CAROL, false));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::TargetNotMember)
    );
}

#[test]
fn leaving_and_coming_back() {
    let mut journal = Journal::with_knobs(knobs_with_admission(Admission::Open));
    let join = journal.add_on_genesis(CAROL, &join_request());
    let left = journal.add(CAROL, &leave(), &[join]);
    let request_again = journal.add(CAROL, &join_request(), &[left]);
    let state = assert_same_in_any_order(&journal);
    assert!(!is_member(&state, CAROL));
    assert_eq!(
        rejected_error(&state, request_again),
        Some(JournalError::RejoinNeedsInvite)
    );

    // A new invite brings her back.
    let back = invite_in(&mut journal, ALICE, CAROL, 1, left);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        state.current().member(&CAROL.id()).unwrap().admit,
        Some(back)
    );
}

#[test]
fn revoked_member_comes_back_only_by_invite() {
    let mut journal = Journal::with_knobs(knobs_with_admission(Admission::Approval));
    let carol = invite_on_genesis(&mut journal, ALICE, CAROL, 1);
    let revoke = journal.add(ALICE, &revoke_member(CAROL, false), &[carol]);
    let request = journal.add(CAROL, &join_request(), &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, request),
        Some(JournalError::RejoinNeedsInvite)
    );
    invite_in(&mut journal, BOB, CAROL, 2, revoke);
    let state = assert_same_in_any_order(&journal);
    assert!(is_member(&state, CAROL));
}

#[test]
fn an_admin_who_leaves_loses_the_role_for_good() {
    let mut journal = Journal::new();
    let left = journal.add_on_genesis(BOB, &leave());
    let back = invite_in(&mut journal, ALICE, BOB, 1, left);
    let tries = journal.add(BOB, &set_quota(9), &[back]);
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    assert!(now.is_member(&BOB.id()), "back as a plain member");
    assert!(!now.is_admin(&BOB.id()));
    assert_eq!(rejected_error(&state, tries), Some(JournalError::NotAdmin));
}

#[test]
fn only_members_leave() {
    let mut journal = Journal::new();
    let stranger = journal.add_on_genesis(CAROL, &leave());
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, stranger),
        Some(JournalError::NotMember)
    );
}

/// Carol invites Dave, Dave invites Erin. Returns the last admit.
fn chain(journal: &mut Journal) -> Id {
    let carol = invite_on_genesis(journal, ALICE, CAROL, 1);
    let dave = invite_in(journal, CAROL, DAVE, 2, carol);
    invite_in(journal, DAVE, ERIN, 3, dave)
}

#[test]
fn branch_revoke_follows_the_invite_tree() {
    let mut journal = Journal::without_probation();
    let erin = chain(&mut journal);
    journal.add(ALICE, &revoke_member(CAROL, true), &[erin]);
    let state = assert_same_in_any_order(&journal);
    assert!(!is_member(&state, CAROL));
    assert!(!is_member(&state, DAVE), "invited by Carol");
    assert!(!is_member(&state, ERIN), "invited by Dave");
    assert!(is_member(&state, ALICE) && is_member(&state, BOB));
}

#[test]
fn plain_revoke_leaves_the_branch_alone() {
    let mut journal = Journal::without_probation();
    let erin = chain(&mut journal);
    journal.add(ALICE, &revoke_member(CAROL, false), &[erin]);
    let state = assert_same_in_any_order(&journal);
    assert!(!is_member(&state, CAROL));
    assert!(is_member(&state, DAVE) && is_member(&state, ERIN));
}

#[test]
fn revoking_a_member_revokes_their_invites() {
    let mut journal = Journal::without_probation();
    let carol = invite_on_genesis(&mut journal, ALICE, CAROL, 1);
    let invite = journal.add(CAROL, &new_invite(2, 1), &[carol]);
    let revoke = journal.add(ALICE, &revoke_member(CAROL, false), &[invite]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 2, DAVE), &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, dave),
        Some(JournalError::InviteRevoked)
    );
}

#[test]
fn invite_revoke_rules() {
    let mut journal = Journal::without_probation();
    let carol = invite_on_genesis(&mut journal, ALICE, CAROL, 1);
    let invite = journal.add(CAROL, &new_invite(2, 1), &[carol]);
    let no_reason = journal.add(BOB, &revoke_invite(invite, None), &[invite]);
    let by_admin = journal.add(
        BOB,
        &revoke_invite(invite, Some(ReasonCode::Rules)),
        &[invite],
    );
    let by_owner = journal.add(CAROL, &revoke_invite(invite, None), &[invite]);
    let dave = invite_in(&mut journal, ALICE, DAVE, 3, carol);
    let by_stranger = journal.add(
        DAVE,
        &revoke_invite(invite, Some(ReasonCode::Spam)),
        &[invite, dave],
    );
    let late = journal.add(
        ERIN,
        &admit_with(journal.id(), invite, 2, ERIN),
        &[by_owner],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, no_reason),
        Some(JournalError::ReasonRequired)
    );
    assert!(state.accepted.contains_key(&by_admin));
    assert!(
        state.accepted.contains_key(&by_owner),
        "owners need no reason"
    );
    assert_eq!(
        rejected_error(&state, by_stranger),
        Some(JournalError::NotAdmin)
    );
    assert_eq!(
        rejected_error(&state, late),
        Some(JournalError::InviteRevoked)
    );
}
