// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::PostRights;
use journal_core::{Id, JournalError};

/// Alice makes a topic and Carol joins. Returns (journal, topic, Carol's admit).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

#[test]
fn a_device_numbers_its_entries_in_order() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let second = journal.add_with_key(CAROL, &key, &new_post(topic), &[first]);
    let third = journal.add_with_key(CAROL, &key, &comment(first), &[second]);
    let state = assert_same_in_any_order(&journal);
    for id in [first, second, third] {
        assert!(
            state.accepted.contains_key(&id),
            "{:?}",
            rejected_error(&state, id)
        );
    }
    assert!(state.forks.is_empty());
}

#[test]
fn a_skipped_number_is_refused() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let jump = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 5, Some(first));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, jump), Some(JournalError::BadChain));
}

#[test]
fn prev_must_be_the_same_device() {
    let (mut journal, topic, carol) = forum();
    let bobs = journal.add_with_key(BOB, &BOB.key(), &new_post(topic), &[carol]);
    let borrowed = journal.add_custom(
        CAROL,
        &CAROL.key(),
        &new_post(topic),
        &[bobs],
        1,
        Some(bobs),
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, borrowed),
        Some(JournalError::BadChain)
    );
}

#[test]
fn prev_must_be_in_the_past() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let unseen = journal.add_custom(CAROL, &key, &new_post(topic), &[carol], 1, Some(first));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, unseen),
        Some(JournalError::PrevNotInPast)
    );
}

#[test]
fn a_reused_number_is_caught_and_flagged() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let one = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    let other = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.forks.len(), 1);
    let proof = &state.forks[0];
    assert_eq!(proof.signer, key.public_key(), "the proof names the device");
    assert_eq!(proof.seq, 1);
    let mut both = vec![one, other];
    both.sort();
    assert_eq!(proof.entries, both);
    for id in [one, other] {
        assert!(!state.accepted.contains_key(&id), "both void");
        assert!(state.links.contains_key(&id), "but kept as links");
    }
    assert!(state.accepted.contains_key(&first), "earlier entries stand");
}

#[test]
fn a_forked_device_cannot_carry_on() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let one = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    let after = journal.add_custom(CAROL, &key, &new_post(topic), &[one], 2, Some(one));
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.not_placed.contains(&after),
        "built on a void entry: waits"
    );
}

#[test]
fn void_entries_do_not_strand_honest_entries() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let spam = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    // Bob hadn't heard: his new post lists the void entry as a parent.
    let bobs = journal.add(BOB, &new_post(topic), &[spam]);
    let reply = journal.add(BOB, &comment(spam), &[spam]);
    journal.drop_body(spam);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&bobs),
        "Bob's unrelated post stands"
    );
    assert_eq!(
        rejected_error(&state, reply),
        Some(JournalError::UnknownPost),
        "a reply to the void post is judged as if it never existed"
    );
    assert!(state.links.contains_key(&spam), "void entries need no body");
}

#[test]
fn a_stolen_founder_key_cannot_kill_the_journal() {
    let mut journal = Journal::without_probation();
    let genesis = journal.id();
    let founder_key = journal.entries[0].envelope.signer;
    let key = (1..DEVICES)
        .map(|n| ALICE.device(n))
        .find(|k| k.public_key() == founder_key)
        .unwrap();
    let twin = journal.add_custom(
        ALICE,
        &key,
        &new_topic(PostRights::Members),
        &[genesis],
        0,
        None,
    );
    let topic = journal.add(BOB, &new_topic(PostRights::Members), &[genesis]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.forks.len(), 1);
    assert!(state.links.contains_key(&twin), "the other entry is void");
    assert!(
        state.accepted.contains_key(&topic),
        "the journal carries on"
    );
}

/// Judge the journal as a peer that never got (or dropped) this entry.
fn build_without(journal: &Journal, dropped: Id) -> journal_core::journal::JournalState {
    let entries: Vec<_> = journal
        .entries
        .iter()
        .filter(|e| e.id != dropped)
        .cloned()
        .collect();
    journal_core::journal::build_journal(
        &journal.id(),
        &entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap()
}

#[test]
fn a_rejected_entry_never_makes_a_fork() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let good = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    // Same number, but Carol may not make topics: rejected for its envelope.
    let bad = journal.add_custom(
        CAROL,
        &key,
        &new_topic(PostRights::Members),
        &[first],
        1,
        Some(first),
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, bad), Some(JournalError::NotAdmin));
    assert!(state.accepted.contains_key(&good));
    assert!(state.forks.is_empty());
    // A peer that dropped the rejected entry reaches the same verdicts.
    let dropped = build_without(&journal, bad);
    assert_eq!(dropped.accepted, state.accepted);
    assert_eq!(dropped.links, state.links);
}

#[test]
fn a_bad_body_still_makes_a_fork() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let good = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    let bad_words = Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ]);
    let bad = journal.add_custom_with_content(
        CAROL,
        &key,
        &new_post(topic),
        &[first],
        (1, Some(first)),
        bad_words,
    );
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        state.forks.len(),
        1,
        "the envelopes clash; bodies don't matter"
    );
    for id in [good, bad] {
        assert!(state.links.contains_key(&id), "both void");
    }
    assert_eq!(state.bad_bodies.len(), 1, "the bad body is still proof");

    // A peer that hasn't fetched the bad body yet agrees.
    journal.drop_body(bad);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.forks.len(), 1);
    assert!(state.links.contains_key(&good) && state.links.contains_key(&bad));
}

#[test]
fn a_waiting_entry_counts_once_it_can_be_judged() {
    let (mut journal, topic, carol) = forum();
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let good = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    let unseen = journal.add(BOB, &new_post(topic), &[carol]);
    let clash = journal.add_custom(
        CAROL,
        &key,
        &comment(first),
        &[first, unseen],
        1,
        Some(first),
    );

    // Without Bob's post, the clash can't be judged yet: no fork so far.
    let behind = build_without(&journal, unseen);
    assert!(behind.not_placed.contains(&clash));
    assert!(behind.accepted.contains_key(&good));
    assert!(behind.forks.is_empty());

    // Once it arrives, the peer catches up: behind, never in disagreement.
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.forks.len(), 1);
    assert!(state.links.contains_key(&good) && state.links.contains_key(&clash));
}
