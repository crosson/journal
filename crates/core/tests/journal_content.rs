// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::journal::{JournalState, PostRights};
use journal_core::{Id, JournalError};

/// Alice makes a topic; Carol joins. Returns (journal, topic, Carol's admit).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

fn everything(state: &JournalState) -> BTreeSet<Id> {
    state.accepted.keys().copied().collect()
}

fn stars(state: &JournalState, post: Id) -> usize {
    state.star_count(&post, &everything(state))
}

fn deleted(state: &JournalState, target: Id) -> bool {
    state.is_deleted(&target, &everything(state))
}

#[test]
fn members_post_and_comment() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post) && state.accepted.contains_key(&reply));
    assert!(state.rejected.is_empty());
}

#[test]
fn strangers_cannot_post() {
    let (mut journal, topic, _) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[topic]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, post), Some(JournalError::NotMember));
}

#[test]
fn the_topic_must_be_in_the_posts_past() {
    let (mut journal, topic, _) = forum();
    let blind = journal.add_on_genesis(ALICE, &new_post(topic));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, blind),
        Some(JournalError::UnknownTopic)
    );
}

#[test]
fn archived_topics_take_comments_but_no_posts() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let archive = journal.add(ALICE, &update_topic(topic, None, Some(true)), &[post]);
    let new = journal.add(CAROL, &new_post(topic), &[archive]);
    let reply = journal.add(CAROL, &comment(post), &[archive]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, new),
        Some(JournalError::TopicArchived)
    );
    assert!(state.accepted.contains_key(&reply));
}

#[test]
fn mods_only_topics() {
    let (mut journal, _, carol) = forum();
    let rules = journal.add(ALICE, &new_topic(PostRights::Mods), &[carol]);
    let by_carol = journal.add(CAROL, &new_post(rules), &[rules]);
    let by_alice = journal.add(ALICE, &new_post(rules), &[rules]);
    let reply = journal.add(CAROL, &comment(by_alice), &[by_alice]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_carol),
        Some(JournalError::ModsOnlyTopic)
    );
    assert!(state.accepted.contains_key(&by_alice));
    assert!(state.accepted.contains_key(&reply), "members still comment");
}

#[test]
fn size_limit_uses_body_len_and_goes_forward_only() {
    let (mut journal, topic, carol) = forum();
    let medium = "x".repeat(2_000);
    let before = journal.add_with_words(CAROL, &new_post(topic), &[carol], &medium);
    let shrink = journal.add(
        ALICE,
        &journal_core::journal::JournalFacts::Knobs(journal_core::journal::KnobChanges {
            post_max_bytes: Some(1_000),
            ..Default::default()
        }),
        &[before],
    );
    let after = journal.add_with_words(CAROL, &new_post(topic), &[shrink], &medium);
    let huge = journal.add_with_words(CAROL, &new_post(topic), &[carol], &"x".repeat(33_000));
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&before), "old posts stay valid");
    assert_eq!(rejected_error(&state, after), Some(JournalError::TooBig));
    assert_eq!(rejected_error(&state, huge), Some(JournalError::TooBig));
}

#[test]
fn comments_need_a_post() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let on_topic = journal.add(BOB, &comment(topic), &[reply]);
    let on_comment = journal.add(BOB, &comment(reply), &[reply]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, on_topic),
        Some(JournalError::UnknownPost)
    );
    assert_eq!(
        rejected_error(&state, on_comment),
        Some(JournalError::UnknownPost)
    );
}

#[test]
fn only_the_author_edits_the_original() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let first_edit = journal.add(CAROL, &edit(post), &[post]);
    let edit_of_edit = journal.add(CAROL, &edit(first_edit), &[first_edit]);
    let by_bob = journal.add(BOB, &edit(post), &[post]);
    let nothing = journal.add(CAROL, &edit(Id::hash_of(b"nothing")), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&first_edit));
    assert_eq!(
        rejected_error(&state, edit_of_edit),
        Some(JournalError::NotOriginal)
    );
    assert_eq!(
        rejected_error(&state, by_bob),
        Some(JournalError::NotAuthor)
    );
    assert_eq!(
        rejected_error(&state, nothing),
        Some(JournalError::UnknownTarget)
    );
}

#[test]
fn nothing_new_on_a_deleted_post() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let old_reply = journal.add(BOB, &comment(post), &[post]);
    let gone = journal.add(CAROL, &delete(post), &[old_reply]);
    let reply = journal.add(BOB, &comment(post), &[gone]);
    let star = journal.add(BOB, &star(post, true), &[gone]);
    let fix = journal.add(CAROL, &edit(post), &[gone]);
    let again = journal.add(CAROL, &delete(post), &[gone]);
    let state = assert_same_in_any_order(&journal);
    assert!(deleted(&state, post));
    assert!(
        state.accepted.contains_key(&old_reply),
        "other people's comments stay"
    );
    for id in [reply, star, fix, again] {
        assert_eq!(rejected_error(&state, id), Some(JournalError::Deleted));
    }
}

#[test]
fn a_reply_written_before_seeing_the_delete_stays() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let gone = journal.add(CAROL, &delete(post), &[post]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(deleted(&state, post));
    assert!(state.accepted.contains_key(&gone) && state.accepted.contains_key(&reply));
}

#[test]
fn only_the_author_deletes() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let by_bob = journal.add(BOB, &delete(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_bob),
        Some(JournalError::NotAuthor)
    );
    assert!(!deleted(&state, post));
}

#[test]
fn leaving_with_delete_removes_what_you_wrote_before() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(CAROL, &comment(post), &[post]);
    let bob_post = journal.add(BOB, &new_post(topic), &[reply]);
    let left = journal.add(CAROL, &leave_and_delete(), &[bob_post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&left));
    assert!(deleted(&state, post) && deleted(&state, reply));
    assert!(!deleted(&state, bob_post), "only Carol's own words go");
}

#[test]
fn stars_count_people_and_the_latest_answer_wins() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let own = journal.add(CAROL, &star(post, true), &[post]);
    let twice = journal.add(CAROL, &star(post, true), &[own]);
    let bob_on = journal.add(BOB, &star(post, true), &[post]);
    journal.add(BOB, &star(post, false), &[bob_on]);
    journal.add(ALICE, &star(post, true), &[twice]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        stars(&state, post),
        2,
        "Carol once, Alice; Bob took his back"
    );
}

#[test]
fn star_and_unstar_at_the_same_moment_lower_hash_wins() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let on = journal.add(BOB, &star(post, true), &[post]);
    let off = journal.add(BOB, &star(post, false), &[post]);
    let state = assert_same_in_any_order(&journal);
    let want = if on < off { 1 } else { 0 };
    assert_eq!(stars(&state, post), want);
}

#[test]
fn stars_are_for_posts_only() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let on_comment = journal.add(ALICE, &star(reply, true), &[reply]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, on_comment),
        Some(JournalError::UnknownPost)
    );
}
