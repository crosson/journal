// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::{PostRights, build_journal};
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

/// Post words with a title that breaks the one-line rule.
fn bad_post_words() -> Value {
    Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ])
}

#[test]
fn a_missing_body_means_no_verdict_yet() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        state.not_placed,
        sorted(vec![post, reply]),
        "the reply waits too"
    );
    assert_eq!(
        state.missing_bodies,
        vec![post],
        "only the post waits for a body; the reply waits for its parent"
    );
    assert!(state.rejected.is_empty());
}

#[test]
fn a_deleted_post_needs_no_body() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(post), &[post]);
    let gone = journal.add(CAROL, &delete(post), &[reply]);
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    for id in [post, reply, gone] {
        assert!(state.accepted.contains_key(&id));
    }
    assert!(state.not_placed.is_empty());
}

#[test]
fn a_delete_covers_every_edit() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let fix = journal.add(CAROL, &edit(post), &[post]);
    journal.add(CAROL, &delete(post), &[fix]);
    journal.drop_body(post);
    journal.drop_body(fix);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&fix));
}

#[test]
fn leaving_with_delete_covers_bodies() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    journal.add(CAROL, &leave_and_delete(), &[post]);
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post));
}

#[test]
fn a_bad_body_rejects_the_entry_and_blames_the_device() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add_with_content(CAROL, &new_post(topic), &[carol], bad_post_words());
    let reply = journal.add(BOB, &comment(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, post), Some(JournalError::BadBody));
    assert!(
        state.not_placed.contains(&reply),
        "built on an invalid entry: waits"
    );
    assert_eq!(state.bad_bodies.len(), 1);
    let proof = state.bad_bodies[0];
    assert_eq!(proof.entry, post);
    let signer = journal
        .entries
        .iter()
        .find(|e| e.id == post)
        .unwrap()
        .envelope
        .signer;
    assert_eq!(
        proof.signer, signer,
        "the proof names the device that signed it"
    );
}

#[test]
fn a_covered_bad_body_is_still_proof() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add_with_content(CAROL, &new_post(topic), &[carol], bad_post_words());
    journal.add(CAROL, &delete(post), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post), "covered, so valid");
    assert_eq!(state.bad_bodies.len(), 1);
}

#[test]
fn a_body_that_does_not_match_is_ignored_not_blamed() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let other = journal.add_with_words(CAROL, &new_post(topic), &[carol], "something else");
    let wrong = journal.bodies[&journal.body_hash(other)].clone();
    let hash = journal.body_hash(post);
    journal.bodies.insert(hash, wrong);
    let state = assert_same_in_any_order(&journal);
    assert!(state.not_placed.contains(&post));
    assert!(state.bad_bodies.is_empty());
}

#[test]
fn only_edits_of_posts_change_the_title() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(CAROL, &comment(post), &[post]);
    let retitle = Value::Map(vec![
        (Value::Uint(0), Value::Text("New title".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ]);
    let post_edit = journal.add_with_content(CAROL, &edit(post), &[reply], retitle.clone());
    let reply_edit = journal.add_with_content(CAROL, &edit(reply), &[reply], retitle);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post_edit));
    assert_eq!(
        rejected_error(&state, reply_edit),
        Some(JournalError::BadBody)
    );
    assert_eq!(state.bad_bodies[0].reason, JournalError::TitleOnComment);
}

#[test]
fn losing_a_cover_puts_the_entry_back_to_waiting() {
    // The delete is built on Carol's comment, whose body is missing and which
    // nothing covers. So the comment waits, the delete waits with it, and the
    // post it would have covered waits as well.
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let note = journal.add(CAROL, &comment(post), &[post]);
    let gone = journal.add(CAROL, &delete(post), &[note]);
    journal.drop_body(post);
    journal.drop_body(note);
    let state = assert_same_in_any_order(&journal);
    assert!(state.not_placed.contains(&note));
    assert!(state.not_placed.contains(&gone));
    assert!(state.not_placed.contains(&post), "no delete, no cover");
}

#[test]
fn genesis_body_must_arrive_and_be_good() {
    let mut journal = Journal::new();
    let genesis = journal.id();
    let hash = journal.body_hash(genesis);
    let good = journal.bodies.remove(&hash).unwrap();
    assert_eq!(
        build_journal(
            &genesis,
            &journal.entries,
            &journal.bodies,
            &journal.identities
        ),
        Err(JournalError::GenesisBodyMissing)
    );
    journal.bodies.insert(hash, good);
    assert!(
        build_journal(
            &genesis,
            &journal.entries,
            &journal.bodies,
            &journal.identities
        )
        .is_ok()
    );
}

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids
}
