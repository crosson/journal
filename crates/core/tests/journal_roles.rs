// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::journal::{JournalFacts, JournalState, PostRights, Role, Sweep};
use journal_core::{Id, JournalError};

/// A topic, Carol and Dave joined, and Carol made a mod. Returns
/// (journal, topic, the grant).
fn with_mod_carol(journal: Journal) -> (Journal, Id, Id) {
    let mut journal = journal;
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    let grant = journal.add(ALICE, &grant_mod(CAROL), &[dave]);
    (journal, topic, grant)
}

fn forum() -> (Journal, Id, Id) {
    with_mod_carol(Journal::without_probation())
}

fn all(state: &JournalState) -> BTreeSet<Id> {
    state.accepted.keys().copied().collect()
}

#[test]
fn a_mod_can_moderate() {
    let (mut journal, topic, grant) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[grant]);
    let hidden = journal.add(CAROL, &hide(post, true), &[post]);
    let pinned = journal.add(CAROL, &pin(post, Some(1)), &[hidden]);
    let approved = journal.add(CAROL, &approve(post), &[pinned]);
    let out = journal.add(CAROL, &revoke_member(DAVE, false), &[approved]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.current().is_mod(&CAROL.id()));
    for id in [hidden, pinned, approved, out] {
        assert!(
            state.accepted.contains_key(&id),
            "{:?}",
            rejected_error(&state, id)
        );
    }
}

#[test]
fn a_mod_cannot_prune() {
    let (mut journal, topic, grant) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[grant]);
    let prune_try = journal.add(CAROL, &prune(post), &[post]);
    let sweep_try = journal.add(
        CAROL,
        &revoke_with_sweep(DAVE, Sweep::Prune, false),
        &[post],
    );
    let sweep_hide = journal.add(CAROL, &revoke_with_sweep(DAVE, Sweep::Hide, false), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, prune_try),
        Some(JournalError::NotAdmin)
    );
    assert_eq!(
        rejected_error(&state, sweep_try),
        Some(JournalError::NotAdmin)
    );
    assert!(
        state.accepted.contains_key(&sweep_hide),
        "mods may sweep with hide"
    );
}

#[test]
fn only_admins_grant_and_only_to_members() {
    let (mut journal, _, grant) = forum();
    let by_mod = journal.add(CAROL, &grant_mod(DAVE), &[grant]);
    let to_stranger = journal.add(ALICE, &grant_mod(ERIN), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, by_mod), Some(JournalError::NotAdmin));
    assert_eq!(
        rejected_error(&state, to_stranger),
        Some(JournalError::TargetNotMember)
    );
}

#[test]
fn remove_the_role_first_then_revoke() {
    let (mut journal, _, grant) = forum();
    let too_soon = journal.add(BOB, &revoke_member(CAROL, false), &[grant]);
    let unmod = journal.add(BOB, &remove_mod(CAROL), &[grant]);
    let out = journal.add(BOB, &revoke_member(CAROL, false), &[unmod]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, too_soon),
        Some(JournalError::HoldsRole)
    );
    assert!(state.accepted.contains_key(&out));
    assert!(!state.current().is_member(&CAROL.id()));
}

#[test]
fn removing_a_mod() {
    let (mut journal, topic, grant) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[grant]);
    let by_member = journal.add(DAVE, &remove_mod(CAROL), &[post]);
    let not_a_mod = journal.add(ALICE, &remove_mod(DAVE), &[post]);
    let unmod = journal.add(ALICE, &remove_mod(CAROL), &[post]);
    let late_hide = journal.add(CAROL, &hide(post, true), &[unmod]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_member),
        Some(JournalError::NotAdmin)
    );
    assert_eq!(
        rejected_error(&state, not_a_mod),
        Some(JournalError::NoSuchRole)
    );
    assert_eq!(
        rejected_error(&state, late_hide),
        Some(JournalError::NotMod)
    );
}

#[test]
fn a_mod_can_step_down() {
    let (mut journal, _, grant) = forum();
    journal.add(CAROL, &step_down(CAROL, Role::Mod), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert!(!state.current().is_mod(&CAROL.id()));
    assert!(state.current().is_member(&CAROL.id()), "still a member");
}

#[test]
fn an_admin_can_step_down_alone() {
    let (mut journal, _, grant) = forum();
    let down = journal.add(BOB, &step_down(BOB, Role::Admin), &[grant]);
    let tries = journal.add(BOB, &set_quota(9), &[down]);
    let state = assert_same_in_any_order(&journal);
    assert!(!state.current().is_admin(&BOB.id()));
    assert_eq!(rejected_error(&state, tries), Some(JournalError::NotAdmin));
}

#[test]
fn admin_changes_wait_for_the_quorum_step() {
    let (mut journal, _, grant) = forum();
    let add = JournalFacts::RoleGrant {
        target: CAROL.id(),
        role: Role::Admin,
        quorum: Some(journal_core::journal::Quorum {
            nonce: [1; 16],
            approvals: Vec::new(),
        }),
    };
    let added = journal.add(ALICE, &add, &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, added),
        Some(JournalError::AdminQuorumNotReady)
    );
}

#[test]
fn a_role_graduates_you_for_good() {
    let (mut journal, _, grant) = with_mod_carol(Journal::new());
    let unmod = journal.add(ALICE, &remove_mod(CAROL), &[grant]);
    let invite = journal.add(CAROL, &new_invite(2, 1), &[unmod]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.current().member(&CAROL.id()).unwrap().graduated);
    assert!(
        state.accepted.contains_key(&invite),
        "graduated members may invite"
    );
    assert!(
        !state.current().member(&DAVE.id()).unwrap().graduated,
        "Dave is still on probation"
    );
}

#[test]
fn leaving_drops_the_role() {
    let (mut journal, _, grant) = forum();
    let left = journal.add(CAROL, &leave(), &[grant]);
    let invite = journal.add(ALICE, &new_invite(2, 1), &[left]);
    journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 2, CAROL),
        &[invite],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.current().is_member(&CAROL.id()));
    assert!(
        !state.current().is_mod(&CAROL.id()),
        "back as a plain member"
    );
}

#[test]
fn branch_revoke_skips_role_holders_and_their_branch() {
    // Carol invites Dave and Erin; Dave becomes a mod and invites Mallory.
    let mut journal = Journal::without_probation();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let carols = journal.add(CAROL, &new_invite(2, 2), &[carol]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), carols, 2, DAVE), &[carols]);
    let erin = journal.add(ERIN, &admit_with(journal.id(), carols, 2, ERIN), &[dave]);
    let made_mod = journal.add(ALICE, &grant_mod(DAVE), &[erin]);
    let daves = journal.add(DAVE, &new_invite(3, 1), &[made_mod]);
    let mallory = journal.add(
        MALLORY,
        &admit_with(journal.id(), daves, 3, MALLORY),
        &[daves],
    );
    journal.add(ALICE, &revoke_member(CAROL, true), &[mallory]);
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    assert!(!now.is_member(&CAROL.id()) && !now.is_member(&ERIN.id()));
    assert!(now.is_member(&DAVE.id()), "a role holder is skipped");
    assert!(
        now.is_member(&MALLORY.id()),
        "and so is everyone below them"
    );
}

#[test]
fn grant_and_remove_at_the_same_moment_lower_hash_wins() {
    let (mut journal, _, grant) = forum();
    let again = journal.add(ALICE, &grant_mod(CAROL), &[grant]);
    let unmod = journal.add(BOB, &remove_mod(CAROL), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.current().is_mod(&CAROL.id()), again < unmod);
    assert_eq!(
        state.mods_at(&all(&state)).contains(&CAROL.id()),
        again < unmod
    );
}
