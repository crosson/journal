// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::identity::{Action, DeviceKind, build_identity};
use journal_core::journal::{Approval, JournalState, Role};
use journal_core::{Id, JournalError, SecretKey};

/// Alice, Bob, and Carol are admins; Dave joined. Returns (journal, Dave's admit).
fn three_admins() -> (Journal, Id) {
    let admins = [ALICE.id(), BOB.id(), CAROL.id()];
    let mut journal = Journal::with_admins(&admins, knobs());
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 2));
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    (journal, dave)
}

fn is_admin(state: &JournalState, who: Person) -> bool {
    state.current().is_admin(&who.id())
}

#[test]
fn two_of_three_add_an_admin() {
    let (mut journal, dave) = three_admins();
    let facts = approved(journal.id(), add_admin(DAVE, 1), &[BOB]);
    let added = journal.add(ALICE, &facts, &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&added),
        "{:?}",
        rejected_error(&state, added)
    );
    assert!(is_admin(&state, DAVE));
}

#[test]
fn one_of_three_is_not_enough() {
    let (mut journal, dave) = three_admins();
    let facts = approved(journal.id(), add_admin(DAVE, 1), &[]);
    let alone = journal.add(ALICE, &facts, &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, alone),
        Some(JournalError::NotEnoughApprovals)
    );
    assert!(!is_admin(&state, DAVE));
}

#[test]
fn only_current_admins_count() {
    let (mut journal, dave) = three_admins();
    // Dave approving his own promotion counts for nothing.
    let facts = approved(journal.id(), add_admin(DAVE, 1), &[DAVE]);
    let attempt = journal.add(ALICE, &facts, &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotEnoughApprovals)
    );
}

#[test]
fn the_author_cannot_count_twice() {
    let (mut journal, dave) = three_admins();
    let facts = approved(journal.id(), add_admin(DAVE, 1), &[ALICE]);
    let attempt = journal.add(ALICE, &facts, &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotEnoughApprovals)
    );
}

#[test]
fn a_forged_approval_does_not_count() {
    // Mallory signs with her own key and claims to be Bob.
    let (mut journal, dave) = three_admins();
    let unsigned = add_admin(DAVE, 1);
    let digest = journal_core::journal::quorum_digest("role.grant", &unsigned.to_value()).unwrap();
    let forged = Approval {
        admin: BOB.id(),
        signer: MALLORY.key().public_key(),
        sig: MALLORY
            .key()
            .sign_approval(&journal.id(), "role.grant", &digest),
    };
    let attempt = journal.add(ALICE, &with_approvals(unsigned, vec![forged]), &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotEnoughApprovals)
    );
}

#[test]
fn an_approval_from_a_web_key_does_not_count() {
    let (mut journal, dave) = three_admins();
    let web = SecretKey::from_bytes(&[201; 32]);
    let mut web_cert = BOB.cert(DeviceKind::Web, &[Action::Post]);
    web_cert.device_pub = web.public_key();
    let log = BOB.log_with(&[BOB.cert(DeviceKind::App, &ALL_ACTIONS), web_cert]);
    journal
        .identities
        .insert(BOB.id(), build_identity(&BOB.id(), &log).unwrap());
    let unsigned = add_admin(DAVE, 1);
    let digest = journal_core::journal::quorum_digest("role.grant", &unsigned.to_value()).unwrap();
    let from_web = Approval {
        admin: BOB.id(),
        signer: web.public_key(),
        sig: web.sign_approval(&journal.id(), "role.grant", &digest),
    };
    let attempt = journal.add(ALICE, &with_approvals(unsigned, vec![from_web]), &[dave]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotEnoughApprovals)
    );
}

#[test]
fn an_approval_for_something_else_does_not_count() {
    let (mut journal, dave) = three_admins();
    // Bob approved making Erin an admin; Alice reuses it for Dave.
    let for_erin = approved(journal.id(), add_admin(ERIN, 1), &[BOB]);
    let bobs_yes = match for_erin {
        journal_core::journal::JournalFacts::RoleGrant { quorum, .. } => quorum.unwrap().approvals,
        _ => unreachable!(),
    };
    let attempt = journal.add(
        ALICE,
        &with_approvals(add_admin(DAVE, 1), bobs_yes),
        &[dave],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, attempt),
        Some(JournalError::NotEnoughApprovals)
    );
}

#[test]
fn old_approvals_cannot_be_replayed() {
    let (mut journal, dave) = three_admins();
    let add = approved(journal.id(), add_admin(DAVE, 1), &[BOB]);
    let added = journal.add(ALICE, &add, &[dave]);
    // Four admins now, so removing Dave takes three: Bob, Carol, and Alice.
    let removal = approved(journal.id(), remove_admin(DAVE, 2), &[CAROL, ALICE]);
    let removed = journal.add(BOB, &removal, &[added]);
    // Someone re-sends the very same "add Dave" with its old approvals.
    let replay = journal.add(ALICE, &add, &[removed]);
    let fresh = approved(journal.id(), add_admin(DAVE, 3), &[CAROL]);
    let again = journal.add(BOB, &fresh, &[removed]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&removed),
        "{:?}",
        rejected_error(&state, removed)
    );
    assert_eq!(rejected_error(&state, replay), Some(JournalError::Replayed));
    assert!(
        state.accepted.contains_key(&again),
        "a new nonce and fresh approvals work"
    );
    assert!(is_admin(&state, DAVE));
}

#[test]
fn removing_an_admin_needs_a_quorum() {
    let (mut journal, dave) = three_admins();
    let alone = journal.add(
        ALICE,
        &approved(journal.id(), remove_admin(CAROL, 1), &[]),
        &[dave],
    );
    let together = journal.add(
        ALICE,
        &approved(journal.id(), remove_admin(CAROL, 2), &[BOB]),
        &[dave],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, alone),
        Some(JournalError::NotEnoughApprovals)
    );
    assert!(state.accepted.contains_key(&together));
    assert!(!is_admin(&state, CAROL));
    assert!(state.current().is_member(&CAROL.id()), "still a member");
}

#[test]
fn with_two_admins_both_must_agree() {
    let mut journal = Journal::new();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let alone = journal.add(
        ALICE,
        &approved(journal.id(), add_admin(DAVE, 1), &[]),
        &[dave],
    );
    let both = journal.add(
        ALICE,
        &approved(journal.id(), add_admin(DAVE, 2), &[BOB]),
        &[dave],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, alone),
        Some(JournalError::NotEnoughApprovals)
    );
    assert!(state.accepted.contains_key(&both));
}

#[test]
fn a_missing_approver_identity_means_no_verdict_yet() {
    let (mut journal, dave) = three_admins();
    let added = journal.add(
        ALICE,
        &approved(journal.id(), add_admin(DAVE, 1), &[BOB]),
        &[dave],
    );
    journal.identities.remove(&BOB.id());
    let state = assert_same_in_any_order(&journal);
    assert!(state.not_placed.contains(&added));
    assert!(state.rejected.is_empty());
}

#[test]
fn at_most_sixteen_admins() {
    let mut admins: Vec<Id> = (100u8..115).map(|n| Person(n).id()).collect();
    admins.push(ALICE.id());
    let mut journal = Journal::with_admins(&admins, knobs());
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let seventeenth = journal.add(
        ALICE,
        &approved(journal.id(), add_admin(DAVE, 1), &[]),
        &[dave],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, seventeenth),
        Some(JournalError::TooManyAdmins)
    );
}

#[test]
fn a_new_admin_can_then_moderate() {
    let (mut journal, dave) = three_admins();
    let added = journal.add(
        ALICE,
        &approved(journal.id(), add_admin(DAVE, 1), &[CAROL]),
        &[dave],
    );
    let knob = journal.add(DAVE, &set_quota(9), &[added]);
    let down = journal.add(DAVE, &step_down(DAVE, Role::Admin), &[knob]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&knob) && state.accepted.contains_key(&down));
    assert!(!is_admin(&state, DAVE), "and step down alone");
}
