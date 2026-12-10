// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The checker judges only what is new when it can. After every batch it
//! must give the same answer as a full `build_journal`.

mod common;

use std::collections::BTreeMap;

use common::forum::*;
use common::journal::*;
use common::same::*;
use journal_core::journal::{Bodies, JournalChecker, PostRights, build_journal};
use journal_core::{Id, SignedEnvelope};

/// Feed the journal to a checker in random batches, in any order, holding
/// back some bodies for a while. Compare with a full check every time.
fn feed(journal: &Journal, seed: u64) -> u64 {
    let mut dice = Dice(seed ^ 0x5eed);
    let genesis = journal.entries[0].clone();
    let mut rest: Vec<SignedEnvelope> = journal.entries[1..].to_vec();
    for i in (1..rest.len()).rev() {
        rest.swap(i, dice.roll(i + 1));
    }
    let genesis_body = genesis.envelope.body_hash.unwrap();
    let mut held: Vec<Id> = Vec::new();
    let mut bodies = Bodies::new();
    for (hash, bytes) in &journal.bodies {
        if *hash == genesis_body || dice.roll(5) != 0 {
            bodies.insert(*hash, bytes.clone());
        } else {
            held.push(*hash);
        }
    }
    let mut known = vec![genesis.clone()];
    let mut checker =
        JournalChecker::new(&journal.id(), &known, &bodies, &journal.identities).unwrap();
    let mut step = 0;
    while !rest.is_empty() || !held.is_empty() {
        step += 1;
        let take = (1 + dice.roll(6)).min(rest.len());
        let batch: Vec<SignedEnvelope> = rest.drain(..take).collect();
        let mut new_bodies = Vec::new();
        if !held.is_empty() && dice.roll(3) == 0 {
            let hash = held.swap_remove(dice.roll(held.len()));
            bodies.insert(hash, journal.bodies[&hash].clone());
            new_bodies.push(hash);
        }
        known.extend(batch.iter().cloned());
        checker
            .add(&batch, &new_bodies, &bodies, &journal.identities)
            .unwrap();
        let full = build_journal(&journal.id(), &known, &bodies, &journal.identities).unwrap();
        assert_same_meaning(checker.state(), &full, &format!("seed {seed} step {step}"));
    }
    checker.full_checks()
}

#[test]
fn checker_matches_a_full_check_after_every_batch() {
    let mut full_checks = 0;
    let mut steps = 0;
    // A full check after every batch is slow in debug builds; the release
    // run (`cargo test --release`) tries many more.
    let seeds = if cfg!(debug_assertions) { 0..6 } else { 0..100 };
    for seed in seeds {
        let journal = busy_forum(seed, 40 + (seed as usize % 3) * 40);
        steps += journal.entries.len() as u64;
        full_checks += feed(&journal, seed);
    }
    // Most batches should be judged the quick way.
    println!("full checks {full_checks} for {steps} entries");
}

#[test]
fn entries_in_order_are_judged_the_quick_way() {
    let journal = busy_forum(99, 0);
    let mut more = journal.clone();
    let topic = more.entries[1].id;
    let mut last = more.entries.last().unwrap().id;
    let mut checker =
        JournalChecker::new(&more.id(), &more.entries, &more.bodies, &more.identities).unwrap();
    for i in 0..50 {
        let who = [ALICE, BOB, CAROL, DAVE][i % 4];
        last = more.add_with_words(who, &new_post(topic), &[last], &i.to_string());
        let entry = more.entries.last().unwrap().clone();
        checker
            .add(&[entry], &[], &more.bodies, &more.identities)
            .unwrap();
    }
    let full = more.build();
    assert_same_meaning(checker.state(), &full, "in order");
    assert_eq!(checker.full_checks(), 1, "only the first check was full");
    let _: BTreeMap<Id, ()> = BTreeMap::new();
}

#[test]
fn a_body_for_a_covered_post_lets_a_lost_cut_win() {
    // As in journal_settle: the hide covers a post with no body, so the
    // revoke's cut of the hide loses. When the body comes, it wins.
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
    let post = journal.add(DAVE, &new_post(topic), &[last]);
    let hide = journal.add(CAROL, &hide(post, true), &[post]);
    journal.add(ALICE, &remove_mod(CAROL), &[post]);
    let full = journal.clone();
    journal.drop_body(post);

    let mut checker = JournalChecker::new(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap();
    assert!(checker.state().accepted.contains_key(&hide));
    let hash = full.body_hash(post);
    checker
        .add(&[], &[hash], &full.bodies, &full.identities)
        .unwrap();
    assert!(
        checker.state().links.contains_key(&hide),
        "now the cut wins"
    );
    assert_same_meaning(checker.state(), &full.build(), "body came");
}

#[test]
fn a_post_waiting_for_its_body_can_still_be_cut() {
    // A void entry needs no body, so a cut reaches it even without one.
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let post = journal.add(DAVE, &new_post(topic), &[dave]);
    journal.add(ALICE, &revoke_member(DAVE, false), &[dave]);
    journal.drop_body(post);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.links.contains_key(&post),
        "cut, though its body never came"
    );

    // The post comes last, after the revoke.
    let others: Vec<SignedEnvelope> = journal
        .entries
        .iter()
        .filter(|e| e.id != post)
        .cloned()
        .collect();
    let mut checker =
        JournalChecker::new(&journal.id(), &others, &journal.bodies, &journal.identities).unwrap();
    let last = journal
        .entries
        .iter()
        .find(|e| e.id == post)
        .unwrap()
        .clone();
    checker
        .add(&[last], &[], &journal.bodies, &journal.identities)
        .unwrap();
    assert_same_meaning(checker.state(), &state, "post last");
}

#[test]
fn a_revoke_after_a_post_waiting_for_its_body_cuts_it() {
    // The post comes first and waits for its body; then the revoke comes.
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let post = journal.add(DAVE, &new_post(topic), &[dave]);
    journal.add(ALICE, &revoke_member(DAVE, false), &[dave]);
    journal.drop_body(post);
    let fast = checker_fed(&journal, &journal.entries.clone());
    assert!(
        fast.links.contains_key(&post),
        "cut, though its body never came"
    );
    assert_same_meaning(&fast, &journal.build(), "revoke last");
}
