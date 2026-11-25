// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Admin proposals inside the journal (SPEC §6.9): they carry approvals,
//! change nothing, and a cancel sticks. Every check runs in shuffled orders.

mod common;

use common::journal::*;
use journal_core::journal::{Approval, JournalFacts, OwnApproval, PostRights, Role, quorum_digest};
use journal_core::{Id, JournalError, SecretKey};

/// Alice and Bob are the admins; Carol is a member.
fn forum() -> (Journal, Id) {
    let mut knobs = knobs();
    knobs.probation_posts = 0;
    let mut journal = Journal::with_admins(&[ALICE.id(), BOB.id()], knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, carol)
}

fn own(journal: &Journal, action: &JournalFacts, key: &SecretKey) -> OwnApproval {
    let digest = quorum_digest(action.entry_type(), &action.to_value()).unwrap();
    OwnApproval {
        signer: key.public_key(),
        sig: key.sign_approval(&journal.id(), action.entry_type(), &digest),
    }
}

fn propose(journal: &Journal, action: &JournalFacts, key: &SecretKey) -> JournalFacts {
    JournalFacts::QuorumPropose {
        action: action.entry_type().to_string(),
        facts: action.to_value(),
        approval: own(journal, action, key),
    }
}

fn approve_it(
    journal: &Journal,
    proposal: Id,
    action: &JournalFacts,
    key: &SecretKey,
) -> JournalFacts {
    JournalFacts::QuorumApprove {
        proposal,
        approval: own(journal, action, key),
    }
}

/// The action with the carried approval of `who` copied in.
fn with_carried(
    journal: &Journal,
    action: &JournalFacts,
    who: Person,
    key: &SecretKey,
) -> JournalFacts {
    let carried = own(journal, action, key);
    with_approvals(
        action.clone(),
        vec![Approval {
            admin: who.id(),
            signer: carried.signer,
            sig: carried.sig,
        }],
    )
}

fn is_admin(state: &journal_core::journal::JournalState, who: Person) -> bool {
    state.current().is_admin(&who.id())
}

#[test]
fn an_admin_proposes_and_another_publishes_with_the_carried_approval() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let alice = ALICE.device(40);
    let proposal =
        journal.add_with_key(ALICE, &alice, &propose(&journal, &action, &alice), &[carol]);
    let done = journal.add(
        BOB,
        &with_carried(&journal, &action, ALICE, &alice),
        &[proposal],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&proposal));
    assert!(state.accepted.contains_key(&done));
    assert!(is_admin(&state, CAROL));
}

#[test]
fn a_proposal_alone_changes_nothing() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let alice = ALICE.device(40);
    let bob = BOB.device(40);
    let proposal =
        journal.add_with_key(ALICE, &alice, &propose(&journal, &action, &alice), &[carol]);
    let yes = journal.add_with_key(
        BOB,
        &bob,
        &approve_it(&journal, proposal, &action, &bob),
        &[proposal],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&yes));
    assert!(!is_admin(&state, CAROL), "nobody published the action");
}

#[test]
fn only_admins_propose_or_approve() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let key = CAROL.device(40);
    let by_carol = journal.add_with_key(CAROL, &key, &propose(&journal, &action, &key), &[carol]);
    let alice = ALICE.device(40);
    let proposal =
        journal.add_with_key(ALICE, &alice, &propose(&journal, &action, &alice), &[carol]);
    // A fresh device: the first one's last entry was refused.
    let other = CAROL.device(41);
    let carol_yes = journal.add_with_key(
        CAROL,
        &other,
        &approve_it(&journal, proposal, &action, &other),
        &[proposal],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_carol),
        Some(JournalError::NotAdmin)
    );
    assert_eq!(
        rejected_error(&state, carol_yes),
        Some(JournalError::NotAdmin)
    );
}

#[test]
fn the_carried_approval_must_be_by_the_entrys_own_signer() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let signer = ALICE.device(40);
    let other = ALICE.device(41);
    let facts = propose(&journal, &action, &other);
    let proposal = journal.add_with_key(ALICE, &signer, &facts, &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, proposal),
        Some(JournalError::BadOwnApproval)
    );
}

#[test]
fn approving_needs_a_proposal_seen_first() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let bob = BOB.device(40);
    let yes = journal.add_with_key(
        BOB,
        &bob,
        &approve_it(&journal, carol, &action, &bob),
        &[carol],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, yes),
        Some(JournalError::NotAProposal)
    );
}

#[test]
fn a_cancel_sticks() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let alice = ALICE.device(40);
    let bob = BOB.device(40);
    let proposal =
        journal.add_with_key(ALICE, &alice, &propose(&journal, &action, &alice), &[carol]);
    let by_bob = journal.add_with_key(
        BOB,
        &bob,
        &JournalFacts::QuorumCancel { proposal },
        &[proposal],
    );
    let cancel = journal.add_with_key(
        ALICE,
        &alice,
        &JournalFacts::QuorumCancel { proposal },
        &[proposal],
    );
    // A fresh device: the first one's cancel was refused.
    let bob2 = BOB.device(41);
    let late_yes = journal.add_with_key(
        BOB,
        &bob2,
        &approve_it(&journal, proposal, &action, &bob2),
        &[cancel],
    );
    let late_do = journal.add(
        BOB,
        &with_carried(&journal, &action, ALICE, &alice),
        &[cancel],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_bob),
        Some(JournalError::NotProposer)
    );
    assert!(state.accepted.contains_key(&cancel));
    assert_eq!(
        rejected_error(&state, late_yes),
        Some(JournalError::ProposalCancelled)
    );
    assert_eq!(
        rejected_error(&state, late_do),
        Some(JournalError::ProposalCancelled)
    );
    assert!(!is_admin(&state, CAROL));
}

#[test]
fn an_action_that_never_saw_the_cancel_still_counts() {
    let (mut journal, carol) = forum();
    let action = add_admin(CAROL, 1);
    let alice = ALICE.device(40);
    let proposal =
        journal.add_with_key(ALICE, &alice, &propose(&journal, &action, &alice), &[carol]);
    // Bob publishes at the same time Alice cancels: neither saw the other.
    let done = journal.add(
        BOB,
        &with_carried(&journal, &action, ALICE, &alice),
        &[proposal],
    );
    journal.add_with_key(
        ALICE,
        &alice,
        &JournalFacts::QuorumCancel { proposal },
        &[proposal],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&done));
    assert!(is_admin(&state, CAROL));
}

#[test]
fn only_quorum_actions_with_no_approvals_may_be_proposed() {
    let (mut journal, carol) = forum();
    let alice = ALICE.device(40);
    let mod_grant = JournalFacts::RoleGrant {
        target: CAROL.id(),
        role: Role::Mod,
        quorum: None,
    };
    let not_quorum = JournalFacts::QuorumPropose {
        action: mod_grant.entry_type().to_string(),
        facts: mod_grant.to_value(),
        approval: own(&journal, &add_admin(CAROL, 1), &alice),
    };
    let first = journal.add_with_key(ALICE, &alice, &not_quorum, &[carol]);
    let approved = approved(journal.id(), add_admin(CAROL, 2), &[BOB]);
    let with_approvals = journal.add_with_key(
        ALICE,
        &alice,
        &propose(&journal, &approved, &alice),
        &[first],
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, first),
        Some(JournalError::NotAQuorumAction)
    );
    assert_eq!(
        rejected_error(&state, with_approvals),
        Some(JournalError::NotAQuorumAction)
    );
}
