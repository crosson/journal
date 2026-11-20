// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Facts beat choices; earlier choices beat later ones (SPEC §9.4). Nothing
//! counts unless its own entry is in the final result.

mod common;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{JournalState, PostRights};

/// Bob and Dave are members; Carol is a mod.
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    let last = journal.add(ALICE, &grant_mod(CAROL), &[dave]);
    (journal, topic, last)
}

/// Check order doesn't matter on the first try only; it costs many builds.
fn build(journal: &Journal, first: bool) -> JournalState {
    if first {
        assert_same_in_any_order(journal)
    } else {
        journal.build()
    }
}

fn is_placed(state: &JournalState, id: Id) -> bool {
    state.accepted.contains_key(&id) || state.links.contains_key(&id)
}

#[test]
fn a_waiting_revoke_cuts_nothing_until_it_is_placed() {
    let (mut journal, topic, last) = forum();
    // Alice's new topic has no body yet, so her revoke on top of it waits.
    let other_topic = journal.add(ALICE, &new_topic(PostRights::Members), &[last]);
    let revoke = journal.add(ALICE, &revoke_member(DAVE, false), &[other_topic]);
    // Dave posts at the same moment.
    let post = journal.add(DAVE, &new_post(topic), &[last]);
    let full = journal.clone();
    journal.drop_body(other_topic);

    let state = assert_same_in_any_order(&journal);
    assert!(state.not_placed.contains(&revoke), "the revoke waits");
    assert!(state.accepted.contains_key(&post), "Dave's post stands");

    // When the body comes, the revoke is placed and its cut applies.
    let state = assert_same_in_any_order(&full);
    assert!(state.accepted.contains_key(&revoke));
    assert!(state.links.contains_key(&post), "now Dave's post is cut");
}

#[test]
fn a_cut_that_would_undo_its_own_revocation_loses() {
    let (mut journal, topic, last) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[last]);
    // Carol hides the post. Alice saw the post but not the hide.
    let hide = journal.add(CAROL, &hide(post, true), &[post]);
    let revoke = journal.add(ALICE, &remove_mod(CAROL), &[post]);
    // The post's body is gone; only the hide lets it in.
    journal.drop_body(post);

    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&revoke),
        "the revocation stands"
    );
    assert!(
        state.accepted.contains_key(&hide),
        "its cut lost on the hide"
    );
    assert!(
        state.accepted.contains_key(&post),
        "the hide still covers it"
    );
    assert!(!state.current().is_mod(&CAROL.id()), "Carol is no mod now");
}

#[test]
fn a_cut_still_applies_where_it_undoes_nothing() {
    // Different words give different hashes, so the hides sort both ways.
    for (n, words) in ["one", "two", "three", "four", "five", "six"]
        .iter()
        .enumerate()
    {
        let (mut journal, topic, last) = forum();
        let post = journal.add(DAVE, &new_post(topic), &[last]);
        let other = journal.add_with_words(DAVE, &new_post(topic), &[last], words);
        // Carol hides two posts; only the first post's body is missing.
        let first_hide = journal.add(CAROL, &hide(post, true), &[post]);
        let second_hide = journal.add(CAROL, &hide(other, true), &[other]);
        let revoke = journal.add(ALICE, &remove_mod(CAROL), &[post, other]);
        journal.drop_body(post);

        let state = build(&journal, n == 0);
        assert!(state.accepted.contains_key(&revoke));
        assert!(state.accepted.contains_key(&first_hide), "this cut lost");
        assert!(
            state.links.contains_key(&second_hide),
            "{words}: this cut applies"
        );
        assert!(state.accepted.contains_key(&other));
    }
}

#[test]
fn a_fork_with_a_waiting_side_is_no_fork() {
    let (mut journal, topic, last) = forum();
    let key = CAROL.key();
    let base = journal.add_with_key(CAROL, &key, &new_post(topic), &[last]);
    let seq = journal
        .entries
        .iter()
        .find(|e| e.id == base)
        .unwrap()
        .envelope
        .seq;
    // Alice's topic has no body yet; one side of the clash builds on it.
    let other_topic = journal.add(ALICE, &new_topic(PostRights::Members), &[base]);
    let one = journal.add_custom(CAROL, &key, &new_post(topic), &[base], seq + 1, Some(base));
    let other = journal.add_custom(
        CAROL,
        &key,
        &new_post(topic),
        &[other_topic],
        seq + 1,
        Some(base),
    );
    let full = journal.clone();
    journal.drop_body(other_topic);

    let state = assert_same_in_any_order(&journal);
    assert!(state.forks.is_empty(), "a waiting entry never counts");
    assert!(state.accepted.contains_key(&one));
    assert!(!is_placed(&state, other));

    // With the body here, both sides are in, so it is a fork.
    let state = assert_same_in_any_order(&full);
    assert_eq!(state.forks.len(), 1);
    assert!(state.links.contains_key(&one) && state.links.contains_key(&other));
}

#[test]
fn a_later_cut_cannot_undo_an_earlier_revocation() {
    // Two outcomes are allowed; which one depends on which revocation is
    // earlier in causal order (lower hash first). Words change the hashes.
    let (mut earlier_alice, mut earlier_bob) = (0, 0);
    for n in 0..12 {
        let (mut journal, topic, last) = forum();
        let post = journal.add_with_words(DAVE, &new_post(topic), &[last], &n.to_string());
        let hide = journal.add(CAROL, &hide(post, true), &[post]);
        let dave_post = journal.add(DAVE, &new_post(topic), &[last]);
        // Alice saw the hide and removes Dave, cutting his other post.
        let remove_dave = journal.add(ALICE, &revoke_member(DAVE, false), &[hide]);
        // Bob saw neither and removes Carol as mod, which would cut the hide.
        let bob_post = journal.add_with_words(BOB, &new_post(topic), &[last], &n.to_string());
        let remove_carol = journal.add(BOB, &remove_mod(CAROL), &[bob_post]);
        journal.drop_body(post);

        let state = build(&journal, n == 0);
        assert!(state.accepted.contains_key(&remove_carol));
        let alice_wins = state.accepted.contains_key(&remove_dave)
            && state.links.contains_key(&dave_post)
            && state.accepted.contains_key(&hide)
            && state.accepted.contains_key(&post);
        let bob_wins = !is_placed(&state, remove_dave)
            && state.accepted.contains_key(&dave_post)
            && !state.accepted.contains_key(&hide)
            && !is_placed(&state, post);
        assert!(alice_wins != bob_wins, "{n}: one clean outcome");
        if alice_wins {
            earlier_alice += 1;
        } else {
            earlier_bob += 1;
        }
    }
    assert!(
        earlier_alice > 0 && earlier_bob > 0,
        "{earlier_alice} {earlier_bob}"
    );
}
