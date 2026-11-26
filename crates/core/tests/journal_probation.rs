// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::journal::{JournalState, Knobs, Past, PostRights};
use journal_core::{Id, JournalError};

/// A topic, and Carol joined. Default knobs: bar 3, approval on.
fn forum_with(knobs: Knobs) -> (Journal, Id, Id) {
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

fn forum() -> (Journal, Id, Id) {
    forum_with(knobs())
}

fn all(state: &JournalState) -> Past {
    state.everything()
}

fn graduated(state: &JournalState, who: Person) -> bool {
    state.current().member(&who.id()).unwrap().graduated
}

/// Carol posts and Alice approves, `n` times. Returns the last approval.
fn approved_posts(journal: &mut Journal, topic: Id, after: Id, n: usize) -> Id {
    let mut last = after;
    for _ in 0..n {
        let post = journal.add(CAROL, &new_post(topic), &[last]);
        last = journal.add(ALICE, &approve(post), &[post]);
    }
    last
}

#[test]
fn new_members_start_on_probation_and_cannot_invite() {
    let (mut journal, _, carol) = forum();
    let invite = journal.add(CAROL, &new_invite(2, 1), &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert!(!graduated(&state, CAROL));
    assert!(
        graduated(&state, ALICE) && graduated(&state, BOB),
        "genesis admins never are"
    );
    assert_eq!(
        rejected_error(&state, invite),
        Some(JournalError::OnProbation)
    );
}

#[test]
fn three_approved_posts_graduate() {
    let (mut journal, topic, carol) = forum();
    let two = approved_posts(&mut journal, topic, carol, 2);
    let too_soon = journal.add(CAROL, &new_invite(2, 1), &[two]);
    let three = approved_posts(&mut journal, topic, two, 1);
    let invite = journal.add(CAROL, &new_invite(3, 1), &[three]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, too_soon),
        Some(JournalError::OnProbation)
    );
    assert!(state.accepted.contains_key(&invite));
    assert!(graduated(&state, CAROL));
}

#[test]
fn unapproved_posts_are_held_and_do_not_count() {
    let (mut journal, topic, carol) = forum();
    let first = journal.add(CAROL, &new_post(topic), &[carol]);
    let second = journal.add(CAROL, &new_post(topic), &[first]);
    let third = journal.add(CAROL, &new_post(topic), &[second]);
    let ok = journal.add(ALICE, &approve(first), &[third]);
    let state = assert_same_in_any_order(&journal);
    assert!(!graduated(&state, CAROL));
    assert!(!state.is_held(&first, &all(&state)), "approved, so shown");
    assert!(state.is_held(&second, &all(&state)));
    assert!(state.accepted.contains_key(&ok));
}

#[test]
fn comments_never_count() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(ALICE, &new_post(topic), &[carol]);
    let mut last = post;
    for _ in 0..3 {
        let reply = journal.add(CAROL, &comment(post), &[last]);
        last = journal.add(ALICE, &approve(reply), &[reply]);
    }
    let state = assert_same_in_any_order(&journal);
    assert!(!graduated(&state, CAROL));
}

#[test]
fn with_approval_off_every_post_counts() {
    let mut k = knobs();
    k.probation_approval = false;
    let (mut journal, topic, carol) = forum_with(k);
    let first = journal.add(CAROL, &new_post(topic), &[carol]);
    let second = journal.add(CAROL, &new_post(topic), &[first]);
    journal.add(CAROL, &new_post(topic), &[second]);
    let state = assert_same_in_any_order(&journal);
    assert!(graduated(&state, CAROL));
    assert!(!state.is_held(&first, &all(&state)), "nothing is held");
}

#[test]
fn turning_approval_on_only_affects_later_posts() {
    let mut k = knobs();
    k.probation_approval = false;
    let (mut journal, topic, carol) = forum_with(k);
    let free = journal.add(CAROL, &new_post(topic), &[carol]);
    let on = journal.add(
        ALICE,
        &journal_core::journal::JournalFacts::Knobs(journal_core::journal::KnobChanges {
            probation_approval: Some(true),
            ..Default::default()
        }),
        &[free],
    );
    let second = journal.add(CAROL, &new_post(topic), &[on]);
    let third = journal.add(CAROL, &new_post(topic), &[second]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        !graduated(&state, CAROL),
        "only the first post counts so far"
    );
    assert!(state.is_held(&third, &all(&state)));

    journal.add(ALICE, &approve(second), &[third]);
    let approve_third = journal.add(ALICE, &approve(third), &[third]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&approve_third));
    assert!(graduated(&state, CAROL), "one free post plus two approved");
}

#[test]
fn approving_a_member_graduates_them_at_once() {
    let (mut journal, _, carol) = forum();
    let welcome = journal.add(ALICE, &approve(CAROL.id()), &[carol]);
    let invite = journal.add(CAROL, &new_invite(2, 1), &[welcome]);
    let state = assert_same_in_any_order(&journal);
    assert!(graduated(&state, CAROL));
    assert!(state.accepted.contains_key(&invite));
}

#[test]
fn bar_zero_means_no_probation() {
    let mut k = knobs();
    k.probation_posts = 0;
    let (journal, _, _) = forum_with(k);
    let state = assert_same_in_any_order(&journal);
    assert!(graduated(&state, CAROL));
}

#[test]
fn graduation_sticks_when_the_bar_is_raised() {
    let (mut journal, topic, carol) = forum();
    let three = approved_posts(&mut journal, topic, carol, 3);
    journal.add(ALICE, &set_probation(10), &[three]);
    let state = assert_same_in_any_order(&journal);
    assert!(graduated(&state, CAROL));
}

#[test]
fn coming_back_starts_probation_over() {
    let (mut journal, _, carol) = forum();
    let welcome = journal.add(ALICE, &approve(CAROL.id()), &[carol]);
    let out = journal.add(ALICE, &revoke_member(CAROL, false), &[welcome]);
    let invite = journal.add(ALICE, &new_invite(2, 1), &[out]);
    journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 2, CAROL),
        &[invite],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(!graduated(&state, CAROL));
}

#[test]
fn probation_stars_count_after_graduation() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(BOB, &new_post(topic), &[carol]);
    let starred = journal.add(CAROL, &star(post, true), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.star_count(&post, &all(&state)), 0);

    journal.add(ALICE, &approve(CAROL.id()), &[starred]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.star_count(&post, &all(&state)), 1);
}

#[test]
fn approve_targets() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(CAROL, &comment(post), &[post]);
    let starred = journal.add(BOB, &star(post, true), &[reply]);
    let on_post = journal.add(ALICE, &approve(post), &[starred]);
    let on_reply = journal.add(ALICE, &approve(reply), &[starred]);
    let on_star = journal.add(ALICE, &approve(starred), &[starred]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&on_post) && state.accepted.contains_key(&on_reply));
    assert_eq!(
        rejected_error(&state, on_star),
        Some(JournalError::UnknownTarget)
    );
}

#[test]
fn the_view_shows_how_far_along_probation_is() {
    let (mut journal, topic, carol) = forum();
    let one = approved_posts(&mut journal, topic, carol, 1);
    journal.add(CAROL, &new_post(topic), &[one]);
    let state = assert_same_in_any_order(&journal);
    let view = journal_core::journal::view_journal(&state, &journal.entries, &journal.bodies);
    let row = view
        .members
        .iter()
        .find(|m| m.identity == CAROL.id())
        .unwrap();
    assert!(row.probation);
    assert_eq!(
        (row.counted_posts, row.bar),
        (1, 3),
        "the held post doesn't count"
    );
}
