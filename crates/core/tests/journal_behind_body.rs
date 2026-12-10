// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Entries that wait behind a post whose body hasn't come. Plain posts,
//! comments, edits, and stars are judged the quick way. Anything that
//! could cut, cover, or fork still gets a full check. Either way the
//! answer matches a full check.

mod common;

use common::journal::*;
use common::same::*;
use journal_core::journal::{JournalChecker, PostRights, build_journal};
use journal_core::{Id, SignedEnvelope};

/// A journal where Dave is a member and has posted with his own key.
struct Setup {
    journal: Journal,
    topic: Id,
    /// Dave's last placed entry, signed with `DAVE.key()` at number 1.
    dave_last: Id,
    /// The entry before it, on the same key.
    dave_first: Id,
}

fn setup() -> Setup {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let key = DAVE.key();
    let dave_first = journal.add_with_key(DAVE, &key, &new_post(topic), &[dave]);
    let dave_last = journal.add_custom(
        DAVE,
        &key,
        &new_post(topic),
        &[dave_first],
        1,
        Some(dave_first),
    );
    Setup {
        journal,
        topic,
        dave_last,
        dave_first,
    }
}

fn entries(journal: &Journal, ids: &[Id]) -> Vec<SignedEnvelope> {
    ids.iter()
        .map(|id| {
            journal
                .entries
                .iter()
                .find(|e| e.id == *id)
                .unwrap()
                .clone()
        })
        .collect()
}

/// A checker, and the entries it holds.
struct Fed {
    checker: JournalChecker,
    known: Vec<SignedEnvelope>,
}

/// A checker holding every entry made so far.
fn checker_for(journal: &Journal) -> Fed {
    let checker = JournalChecker::new(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap();
    Fed {
        checker,
        known: journal.entries.clone(),
    }
}

impl Fed {
    /// Add these entries, then check the answer and say how many full
    /// checks it took.
    fn add(&mut self, journal: &Journal, ids: &[Id]) -> u64 {
        let before = self.checker.full_checks();
        let new = entries(journal, ids);
        self.known.extend(new.iter().cloned());
        self.checker
            .add(&new, &[], &journal.bodies, &journal.identities)
            .unwrap();
        self.compare(journal, "after adding");
        self.checker.full_checks() - before
    }

    fn compare(&self, journal: &Journal, step: &str) {
        let full = build_journal(
            &journal.id(),
            &self.known,
            &journal.bodies,
            &journal.identities,
        )
        .unwrap();
        assert_same_meaning(self.checker.state(), &full, step);
    }
}

#[test]
fn a_chain_behind_a_missing_body_needs_no_full_check() {
    let Setup {
        mut journal,
        topic,
        dave_last,
        ..
    } = setup();
    let mut fed = checker_for(&journal);
    let post = journal.add(DAVE, &new_post(topic), &[dave_last]);
    let reply = journal.add(ALICE, &comment(post), &[post]);
    let other = journal.add(ALICE, &new_post(topic), &[reply]);
    let liked = journal.add(ALICE, &star(post, true), &[other]);
    let fixed = journal.add(DAVE, &edit(post), &[liked]);
    let full = journal.clone();
    journal.drop_body(post);
    journal.drop_body(other);

    assert_eq!(fed.add(&journal, &[post]), 0);
    let chain = [reply, other, liked, fixed];
    assert_eq!(fed.add(&journal, &chain), 0);
    assert!(fed.checker.state().not_placed.contains(&fixed), "waits");
    assert_same_in_any_order(&journal);

    // The post's body comes; the other post still lacks its own.
    let mut bodies = journal.bodies.clone();
    let hash = full.body_hash(post);
    bodies.insert(hash, full.bodies[&hash].clone());
    fed.checker
        .add(&[], &[hash], &bodies, &journal.identities)
        .unwrap();
    journal.bodies = bodies;
    fed.compare(&journal, "body came");
    let state = fed.checker.state();
    assert_eq!(
        fed.checker.full_checks(),
        1,
        "only the first check was full"
    );
    assert!(state.accepted.contains_key(&reply));
    assert!(state.missing_bodies.contains(&other));
    assert_same_in_any_order(&journal);
}

/// Add one entry behind a post whose body is missing: it must take a full
/// check, and still give the full check's answer. The post doesn't see
/// Dave's last entry, so what comes behind it is concurrent with that one.
fn behind_a_missing_body_takes_a_full_check(make: impl FnOnce(&mut Journal, &Setup, Id) -> Id) {
    let mut setup = setup();
    let mut fed = checker_for(&setup.journal);
    let topic = setup.topic;
    let dave_first = setup.dave_first;
    let mut journal = setup.journal.clone();
    let post = journal.add(DAVE, &new_post(topic), &[dave_first]);
    let behind = make(&mut journal, &setup, post);
    journal.drop_body(post);
    setup.journal = journal;
    assert_eq!(fed.add(&setup.journal, &[post]), 0);
    assert_eq!(fed.add(&setup.journal, &[behind]), 1);
    assert_same_in_any_order(&setup.journal);
}

#[test]
fn a_delete_behind_a_missing_body_takes_a_full_check() {
    // It covers the post, so a full check accepts the post without its body.
    behind_a_missing_body_takes_a_full_check(|journal, _, post| {
        journal.add(DAVE, &delete(post), &[post])
    });
}

#[test]
fn a_hide_behind_a_missing_body_takes_a_full_check() {
    behind_a_missing_body_takes_a_full_check(|journal, _, post| {
        journal.add(ALICE, &hide(post, true), &[post])
    });
}

#[test]
fn a_revoke_behind_a_missing_body_takes_a_full_check() {
    behind_a_missing_body_takes_a_full_check(|journal, _, post| {
        journal.add(ALICE, &revoke_member(DAVE, false), &[post])
    });
}

#[test]
fn a_fork_behind_a_missing_body_takes_a_full_check() {
    // Dave's key used number 1 twice: once placed, once behind the post.
    behind_a_missing_body_takes_a_full_check(|journal, setup, post| {
        let first = setup.dave_first;
        let key = DAVE.key();
        journal.add_custom(DAVE, &key, &comment(first), &[post], 1, Some(first))
    });
}

#[test]
fn hiding_another_post_behind_a_missing_body_needs_no_full_check() {
    let Setup {
        mut journal,
        topic,
        dave_last,
        ..
    } = setup();
    let mut fed = checker_for(&journal);
    let post = journal.add(DAVE, &new_post(topic), &[dave_last]);
    let hidden = journal.add(ALICE, &hide(dave_last, true), &[post]);
    journal.drop_body(post);
    assert_eq!(fed.add(&journal, &[post]), 0);
    assert_eq!(fed.add(&journal, &[hidden]), 0);
    assert_same_in_any_order(&journal);
}

#[test]
fn hiding_a_post_whose_edit_waits_for_its_body_takes_a_full_check() {
    // Hidden, the edit would need no body.
    let Setup {
        mut journal,
        topic,
        dave_last,
        ..
    } = setup();
    let mut fed = checker_for(&journal);
    let fixed = journal.add(DAVE, &edit(dave_last), &[dave_last]);
    let post = journal.add(DAVE, &new_post(topic), &[dave_last]);
    let hidden = journal.add(ALICE, &hide(dave_last, true), &[post]);
    journal.drop_body(fixed);
    journal.drop_body(post);
    assert_eq!(fed.add(&journal, &[fixed, post]), 0);
    assert_eq!(fed.add(&journal, &[hidden]), 1);
    assert_same_in_any_order(&journal);
}

#[test]
fn a_body_for_an_entry_behind_a_missing_body_needs_no_full_check() {
    let Setup {
        mut journal,
        topic,
        dave_last,
        ..
    } = setup();
    let mut fed = checker_for(&journal);
    let post = journal.add(DAVE, &new_post(topic), &[dave_last]);
    let reply = journal.add(ALICE, &comment(post), &[post]);
    let full = journal.clone();
    journal.drop_body(post);
    journal.drop_body(reply);
    assert_eq!(fed.add(&journal, &[post, reply]), 0);

    // The reply's body comes; the post still lacks its own.
    let hash = full.body_hash(reply);
    journal.bodies.insert(hash, full.bodies[&hash].clone());
    fed.checker
        .add(&[], &[hash], &journal.bodies, &journal.identities)
        .unwrap();
    fed.compare(&journal, "reply's body came");
    assert_eq!(
        fed.checker.full_checks(),
        1,
        "only the first check was full"
    );
    assert!(fed.checker.state().not_placed.contains(&reply), "waits");
    assert_same_in_any_order(&journal);
}

#[test]
fn an_entry_waiting_for_its_authors_log_needs_no_full_check() {
    // Erin's log hasn't come, so her post waits in every round of a full
    // check too. That used to force a full check on every batch.
    let Setup {
        mut journal,
        topic,
        dave_last,
        ..
    } = setup();
    journal.identities.remove(&ERIN.id());
    let mut fed = checker_for(&journal);
    let waits = journal.add(ERIN, &new_post(topic), &[dave_last]);
    let next = journal.add(ALICE, &new_post(topic), &[dave_last]);
    assert_eq!(fed.add(&journal, &[waits]), 0);
    assert!(fed.checker.state().not_placed.contains(&waits), "waits");
    assert_eq!(fed.add(&journal, &[next]), 0);
    assert_same_in_any_order(&journal);
}
