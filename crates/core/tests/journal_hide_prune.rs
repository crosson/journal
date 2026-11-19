// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::{JournalState, PostRights, Removal, Sweep, removal};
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

fn note(text: &str) -> Value {
    Value::Map(vec![(Value::Uint(0), Value::Text(text.to_string()))])
}

#[test]
fn hide_and_any_mod_can_unhide() {
    let (mut journal, _, post) = forum();
    let hidden = journal.add(ALICE, &hide(post, true), &[post]);
    let reply = journal.add(BOB, &comment(post), &[hidden]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_hidden(&post, &all(&state)));
    assert!(
        state.accepted.contains_key(&reply),
        "hidden posts still take comments"
    );

    journal.add(BOB, &hide(post, false), &[reply]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        !state.is_hidden(&post, &all(&state)),
        "Bob undid Alice's hide"
    );
}

#[test]
fn only_mods_hide_and_only_admins_prune() {
    let (mut journal, _, post) = forum();
    let hide_try = journal.add(CAROL, &hide(post, true), &[post]);
    let prune_try = journal.add(CAROL, &prune(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, hide_try), Some(JournalError::NotMod));
    assert_eq!(
        rejected_error(&state, prune_try),
        Some(JournalError::NotAdmin)
    );
}

#[test]
fn hide_and_prune_targets() {
    let (mut journal, _, post) = forum();
    let fix = journal.add(CAROL, &edit(post), &[post]);
    let starred = journal.add(BOB, &star(post, true), &[fix]);
    let on_edit = journal.add(ALICE, &hide(fix, true), &[starred]);
    let on_star = journal.add(ALICE, &hide(starred, true), &[starred]);
    let prune_edit = journal.add(ALICE, &prune(fix), &[starred]);
    let prune_star = journal.add(ALICE, &prune(starred), &[starred]);
    let gone = journal.add(CAROL, &delete(post), &[starred]);
    let on_deleted = journal.add(ALICE, &hide(post, true), &[gone]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, on_edit),
        Some(JournalError::NotOriginal)
    );
    assert_eq!(
        rejected_error(&state, on_star),
        Some(JournalError::UnknownTarget)
    );
    assert_eq!(
        rejected_error(&state, prune_edit),
        Some(JournalError::NotOriginal)
    );
    assert_eq!(
        rejected_error(&state, prune_star),
        Some(JournalError::NothingToPrune)
    );
    assert_eq!(
        rejected_error(&state, on_deleted),
        Some(JournalError::Deleted)
    );
}

#[test]
fn prune_is_final() {
    let (mut journal, _, post) = forum();
    journal.add(ALICE, &prune(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_pruned(&post, &all(&state)));
}

#[test]
fn a_hidden_post_needs_no_body_even_after_unhide() {
    let (mut journal, _, post) = forum();
    let hidden = journal.add(ALICE, &hide(post, true), &[post]);
    journal.add(BOB, &hide(post, false), &[hidden]);
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post), "covering is permanent");
}

#[test]
fn a_pruned_post_needs_no_body() {
    let (mut journal, _, post) = forum();
    let fix = journal.add(CAROL, &edit(post), &[post]);
    journal.add(ALICE, &prune(post), &[fix]);
    journal.drop_body(post);
    journal.drop_body(fix);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post) && state.accepted.contains_key(&fix));
}

#[test]
fn a_mods_note_can_be_pruned() {
    let (mut journal, _, post) = forum();
    let locked = journal.add_with_content(ALICE, &lock(post, true), &[post], note("rude words"));
    journal.add(BOB, &prune(locked), &[locked]);
    journal.drop_body(locked);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&locked),
        "the lock stands, its note is gone"
    );
    assert!(state.is_locked(&post, &all(&state)));
}

#[test]
fn a_note_body_is_checked_like_any_other() {
    let (mut journal, _, post) = forum();
    let locked = journal.add_with_content(ALICE, &lock(post, true), &[post], note("a note"));
    journal.drop_body(locked);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.not_placed.contains(&locked),
        "no note body yet, nothing covers it"
    );
}

#[test]
fn sweep_hide_hides_what_they_wrote() {
    let (mut journal, topic, post) = forum();
    let bobs = journal.add(BOB, &new_post(topic), &[post]);
    journal.add(
        ALICE,
        &revoke_with_sweep(CAROL, Sweep::Hide, false),
        &[bobs],
    );
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_hidden(&post, &all(&state)));
    assert!(!state.is_hidden(&bobs, &all(&state)));
    assert!(state.accepted.contains_key(&post), "swept, so covered");
}

#[test]
fn sweep_prune_prunes_what_they_wrote() {
    let (mut journal, _, post) = forum();
    let reply = journal.add(CAROL, &comment(post), &[post]);
    journal.add(
        ALICE,
        &revoke_with_sweep(CAROL, Sweep::Prune, false),
        &[reply],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_pruned(&post, &all(&state)) && state.is_pruned(&reply, &all(&state)));
    assert!(!state.is_hidden(&post, &all(&state)), "pruned, not hidden");
}

#[test]
fn branch_sweep_reaches_the_whole_branch() {
    let (mut journal, topic, post) = forum();
    let invite = journal.add(CAROL, &new_invite(2, 1), &[post]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 2, DAVE), &[invite]);
    let daves = journal.add(DAVE, &new_post(topic), &[dave]);
    journal.add(
        ALICE,
        &revoke_with_sweep(CAROL, Sweep::Hide, true),
        &[daves],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_hidden(&post, &all(&state)) && state.is_hidden(&daves, &all(&state)));
}

#[test]
fn a_mod_can_unhide_one_swept_post() {
    let (mut journal, _, post) = forum();
    let swept = journal.add(
        ALICE,
        &revoke_with_sweep(CAROL, Sweep::Hide, false),
        &[post],
    );
    journal.add(BOB, &hide(post, false), &[swept]);
    let state = assert_same_in_any_order(&journal);
    assert!(!state.is_hidden(&post, &all(&state)));
}

#[test]
fn sweeps_only_reach_posts_and_comments() {
    // An ex-admin's mod notes are not swept, only what they posted.
    let (mut journal, _, post) = forum();
    let locked = journal.add_with_content(BOB, &lock(post, true), &[post], note("closing"));
    let left = journal.add(BOB, &leave(), &[locked]);
    let invite = journal.add(ALICE, &new_invite(3, 1), &[left]);
    let back = journal.add(BOB, &admit_with(journal.id(), invite, 3, BOB), &[invite]);
    journal.add(ALICE, &revoke_with_sweep(BOB, Sweep::Prune, false), &[back]);
    let state = assert_same_in_any_order(&journal);
    assert!(!state.is_pruned(&locked, &all(&state)));
}

#[test]
fn an_old_sweep_does_not_reach_posts_after_rejoining() {
    let (mut journal, topic, post) = forum();
    let swept = journal.add(
        ALICE,
        &revoke_with_sweep(CAROL, Sweep::Hide, false),
        &[post],
    );
    let invite = journal.add(ALICE, &new_invite(2, 1), &[swept]);
    let back = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 2, CAROL),
        &[invite],
    );
    let fresh = journal.add(CAROL, &new_post(topic), &[back]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.is_hidden(&post, &all(&state)));
    assert!(
        !state.is_hidden(&fresh, &all(&state)),
        "written after the revoke"
    );
}

fn removed(state: &JournalState, id: Id) -> Option<Removal> {
    removal(state, &id, &all(state))
}

#[test]
fn removal_says_deleted_or_pruned_but_never_hidden() {
    let (mut journal, topic, post) = forum();
    let other = journal.add(CAROL, &new_post(topic), &[post]);
    let third = journal.add(CAROL, &new_post(topic), &[other]);
    journal.add(CAROL, &delete(post), &[third]);
    journal.add(ALICE, &prune(other), &[third]);
    journal.add(ALICE, &hide(third, true), &[third]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(removed(&state, post), Some(Removal::Deleted));
    assert_eq!(removed(&state, other), Some(Removal::Pruned));
    assert_eq!(removed(&state, third), None, "a hidden body stays");
}

#[test]
fn removal_reaches_every_edit() {
    let (mut journal, topic, post) = forum();
    let fix = journal.add(CAROL, &edit(post), &[post]);
    let kept = journal.add(CAROL, &new_post(topic), &[fix]);
    let kept_fix = journal.add(CAROL, &edit(kept), &[kept]);
    journal.add(ALICE, &prune(post), &[kept_fix]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(removed(&state, fix), Some(Removal::Pruned));
    assert_eq!(removed(&state, kept_fix), None);
}

#[test]
fn a_delete_wins_over_a_prune() {
    let (mut journal, _, post) = forum();
    let pruned = journal.add(ALICE, &prune(post), &[post]);
    journal.add(CAROL, &delete(post), &[pruned]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        removed(&state, post),
        Some(Removal::Deleted),
        "the author chose to delete, so nobody keeps a copy"
    );
}

#[test]
fn a_prune_removes_a_mod_note() {
    let (mut journal, _, post) = forum();
    let hidden = journal.add_with_content(ALICE, &hide(post, true), &[post], note("rude"));
    journal.add(BOB, &prune(hidden), &[hidden]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(removed(&state, hidden), Some(Removal::Pruned));
}
