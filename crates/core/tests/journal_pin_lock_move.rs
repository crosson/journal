// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::journal::{JournalState, PostRights};
use journal_core::{Id, JournalError};

/// Alice makes a topic, Carol joins and posts. Returns (journal, topic, post).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    (journal, topic, post)
}

fn all(state: &JournalState) -> BTreeSet<Id> {
    state.accepted.keys().copied().collect()
}

#[test]
fn pins_show_in_position_order() {
    let (mut journal, topic, first) = forum();
    let second = journal.add(CAROL, &new_post(topic), &[first]);
    let third = journal.add(CAROL, &new_post(topic), &[second]);
    // Give the higher hash the lower position, so position order and hash
    // order always disagree.
    let (low, high) = if first < second {
        (first, second)
    } else {
        (second, first)
    };
    let a = journal.add(ALICE, &pin(high, Some(1)), &[third]);
    let b = journal.add(ALICE, &pin(low, Some(2)), &[a]);
    let c = journal.add(ALICE, &pin(third, Some(9)), &[b]);
    journal.add(BOB, &pin(third, None), &[c]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.pinned_in(&topic, &all(&state)), vec![high, low]);
    assert_eq!(
        state.pin_position(&third, &all(&state)),
        None,
        "Bob unpinned it"
    );
}

#[test]
fn same_position_lower_hash_first() {
    let (mut journal, topic, first) = forum();
    let second = journal.add(CAROL, &new_post(topic), &[first]);
    let a = journal.add(ALICE, &pin(first, Some(1)), &[second]);
    journal.add(ALICE, &pin(second, Some(1)), &[a]);
    let state = assert_same_in_any_order(&journal);
    let mut want = vec![first, second];
    want.sort();
    assert_eq!(state.pinned_in(&topic, &all(&state)), want);
}

#[test]
fn only_mods_pin_lock_and_move() {
    let (mut journal, topic, post) = forum();
    let attempts = [
        journal.add(CAROL, &pin(post, Some(1)), &[post]),
        journal.add(CAROL, &lock(post, true), &[post]),
        journal.add(CAROL, &move_post(post, topic), &[post]),
    ];
    let state = assert_same_in_any_order(&journal);
    for id in attempts {
        assert_eq!(rejected_error(&state, id), Some(JournalError::NotMod));
    }
}

#[test]
fn a_lock_stops_new_comments_only() {
    let (mut journal, _, post) = forum();
    let early = journal.add(BOB, &comment(post), &[post]);
    let locked = journal.add(ALICE, &lock(post, true), &[early]);
    let late = journal.add(BOB, &comment(post), &[locked]);
    let fix = journal.add(CAROL, &edit(post), &[locked]);
    let starred = journal.add(BOB, &star(post, true), &[locked]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_locked(&post, &all(&state)));
    assert_eq!(rejected_error(&state, late), Some(JournalError::Locked));
    for id in [early, fix, starred] {
        assert!(state.accepted.contains_key(&id));
    }
}

#[test]
fn any_mod_can_undo_another_mods_lock() {
    let (mut journal, _, post) = forum();
    let locked = journal.add(ALICE, &lock(post, true), &[post]);
    let open = journal.add(BOB, &lock(post, false), &[locked]);
    let reply = journal.add(CAROL, &comment(post), &[open]);
    let state = assert_same_in_any_order(&journal);
    assert!(!state.is_locked(&post, &all(&state)));
    assert!(state.accepted.contains_key(&reply));
}

#[test]
fn moving_a_post_keeps_its_pin() {
    let (mut journal, topic, post) = forum();
    let other = journal.add(ALICE, &new_topic(PostRights::Members), &[post]);
    let pinned = journal.add(ALICE, &pin(post, Some(1)), &[other]);
    journal.add(BOB, &move_post(post, other), &[pinned]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.post_topic(&post, &all(&state)), Some(other));
    assert_eq!(state.pinned_in(&other, &all(&state)), vec![post]);
    assert!(state.pinned_in(&topic, &all(&state)).is_empty());
}

#[test]
fn moving_into_an_archived_topic_is_fine() {
    let (mut journal, _, post) = forum();
    let attic = journal.add(ALICE, &new_topic(PostRights::Members), &[post]);
    let closed = journal.add(ALICE, &update_topic(attic, None, Some(true)), &[attic]);
    journal.add(ALICE, &move_post(post, attic), &[closed]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.post_topic(&post, &all(&state)), Some(attic));
}

#[test]
fn moving_needs_a_known_topic() {
    let (mut journal, _, post) = forum();
    let nowhere = journal.add(ALICE, &move_post(post, Id::hash_of(b"nowhere")), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, nowhere),
        Some(JournalError::UnknownTopic)
    );
}

#[test]
fn nothing_can_be_done_to_a_deleted_post() {
    let (mut journal, topic, post) = forum();
    let gone = journal.add(CAROL, &delete(post), &[post]);
    let attempts = [
        journal.add(ALICE, &pin(post, Some(1)), &[gone]),
        journal.add(ALICE, &lock(post, true), &[gone]),
        journal.add(ALICE, &move_post(post, topic), &[gone]),
    ];
    let state = assert_same_in_any_order(&journal);
    for id in attempts {
        assert_eq!(rejected_error(&state, id), Some(JournalError::Deleted));
    }
}

#[test]
fn concurrent_locks_lower_hash_wins() {
    let (mut journal, _, post) = forum();
    let on = journal.add(ALICE, &lock(post, true), &[post]);
    let off = journal.add(BOB, &lock(post, false), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.is_locked(&post, &all(&state)), on < off);
}
