// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Shared settings must always equal settings worked out from scratch.

mod common;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{JournalState, PostRights};

/// For every accepted entry: the settings it leaves behind are exactly the
/// settings of its past plus itself.
fn assert_shared_right(state: &JournalState) {
    for id in state.accepted.keys() {
        let seen = state.past_of(&[*id]).unwrap();
        let fresh = state.settings_at(&seen);
        assert_eq!(*state.settings_after[id].settings, fresh, "after {id:?}");
    }
}

/// Carol and Dave join on probation (3 approved posts to graduate).
fn probation_forum() -> (Journal, Id, Id) {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    (journal, topic, dave)
}

#[test]
fn graduating_by_posts_and_approvals() {
    let (mut journal, topic, mut last) = probation_forum();
    for _ in 0..3 {
        let post = journal.add(CAROL, &new_post(topic), &[last]);
        let reply = journal.add(BOB, &comment(post), &[post]);
        last = journal.add(BOB, &approve(post), &[reply]);
    }
    let state = assert_same_in_any_order(&journal);
    let carol = state.current().member(&CAROL.id()).cloned().unwrap();
    assert!(carol.graduated, "the test should really graduate Carol");
    assert_shared_right(&state);
}

#[test]
fn knobs_roles_and_revokes() {
    let (mut journal, topic, dave) = probation_forum();
    let knob = journal.add(ALICE, &set_probation(0), &[dave]);
    let post = journal.add(DAVE, &new_post(topic), &[knob]);
    let grant = journal.add(ALICE, &grant_mod(CAROL), &[post]);
    let revoke = journal.add(CAROL, &revoke_member(DAVE, false), &[grant]);
    journal.add(BOB, &comment(post), &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.current().member(&DAVE.id()).is_none(),
        "Dave was removed"
    );
    assert_shared_right(&state);
}

#[test]
fn two_branches_that_each_change_settings_then_merge() {
    let (mut journal, topic, dave) = probation_forum();
    // Two admins act at the same moment, each unaware of the other.
    let left = journal.add(ALICE, &grant_mod(CAROL), &[dave]);
    let right = journal.add(BOB, &set_probation(1), &[dave]);
    let left_post = journal.add(CAROL, &new_post(topic), &[left]);
    let right_post = journal.add(DAVE, &new_post(topic), &[right]);
    journal.add(BOB, &comment(left_post), &[left_post, right_post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.rejected.is_empty(), "{:?}", state.rejected);
    assert_shared_right(&state);
}

#[test]
fn a_post_alone_can_graduate_when_approval_is_off() {
    let mut journal = Journal::with_knobs({
        let mut k = knobs();
        k.probation_approval = false;
        k.probation_posts = 2;
        k
    });
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let mut last = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    for _ in 0..2 {
        last = journal.add(CAROL, &new_post(topic), &[last]);
    }
    journal.add(BOB, &comment(last), &[last]);
    let state = assert_same_in_any_order(&journal);
    let carol = state.current().member(&CAROL.id()).cloned().unwrap();
    assert!(
        carol.graduated,
        "two posts graduate Carol with no approvals"
    );
    assert_shared_right(&state);
}
