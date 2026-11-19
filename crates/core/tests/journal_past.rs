// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Lane clocks must give exactly the causal past a walk of the parents
//! gives, for every pair of entries.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{JournalState, PostRights};

/// The true past of each placed entry, by walking parents.
fn walked_pasts(journal: &Journal, state: &JournalState) -> BTreeMap<Id, BTreeSet<Id>> {
    let placed: BTreeSet<Id> = state
        .accepted
        .keys()
        .chain(state.links.keys())
        .copied()
        .collect();
    let parents: BTreeMap<Id, Vec<Id>> = journal
        .entries
        .iter()
        .map(|e| (e.id, e.envelope.parents.clone()))
        .collect();
    let mut pasts = BTreeMap::new();
    for id in &placed {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<Id> = parents[id].clone();
        while let Some(next) = todo.pop() {
            if seen.insert(next) {
                todo.extend(parents[&next].iter().copied());
            }
        }
        pasts.insert(*id, seen);
    }
    pasts
}

/// Every placed entry's clock answers exactly like the walk, for every entry.
fn assert_exact(journal: &Journal) {
    let state = journal.build();
    // Every entry must be judged, or this test checks less than it seems.
    assert!(
        state.not_placed.is_empty(),
        "{} waiting",
        state.not_placed.len()
    );
    let walked = walked_pasts(journal, &state);
    let everyone: Vec<Id> = journal.entries.iter().map(|e| e.id).collect();
    for (id, truth) in &walked {
        let past = match state.accepted.get(id) {
            Some(entry) => &entry.past,
            None => &state.links[id],
        };
        for other in &everyone {
            let placed = walked.contains_key(other);
            let expected = placed && truth.contains(other);
            assert_eq!(
                state.in_past(past, other),
                expected,
                "{id:?} sees {other:?}?"
            );
        }
    }
}

/// A tiny random number maker, so the test is the same every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 33) as usize) % below
    }
}

/// Six people writing at once, each picking a few random recent entries as
/// parents, so there are many branches and merges. Every entry is valid.
fn tangled(seed: u64, n: usize) -> Journal {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    // Everyone joins first, one after another, so all later entries see it.
    let mut last = topic;
    for (i, who) in [CAROL, DAVE, ERIN, MALLORY].iter().enumerate() {
        let k = i as u8 + 1;
        let invite = journal.add_with_key(ALICE, &ALICE.key(), &new_invite(k, 1), &[last]);
        let admit = admit_with(journal.id(), invite, k, *who);
        last = journal.add_with_key(*who, &who.key(), &admit, &[invite]);
    }
    let mut placed = vec![last];
    let everyone = [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY];
    let mut dice = Dice(seed);
    let mut posts: Vec<Id> = vec![];
    for _ in 0..n {
        let who = everyone[dice.roll(everyone.len())];
        let recent = placed.len().min(8);
        let mut parents = vec![placed[placed.len() - 1 - dice.roll(recent)]];
        let extra = placed[dice.roll(placed.len())];
        if dice.roll(3) == 0 && !parents.contains(&extra) {
            parents.push(extra);
        }
        let id = if posts.is_empty() || dice.roll(4) == 0 {
            let post = journal.add_with_key(who, &who.key(), &new_post(topic), &parents);
            posts.push(post);
            post
        } else {
            // A comment lists its post as a parent, so the post is in its past.
            let post = posts[dice.roll(posts.len())];
            if !parents.contains(&post) {
                parents.push(post);
            }
            journal.add_with_key(who, &who.key(), &comment(post), &parents)
        };
        placed.push(id);
    }
    journal
}

#[test]
fn clocks_match_a_walk_of_the_parents() {
    for seed in 0..8 {
        assert_exact(&tangled(seed, 80));
    }
}

#[test]
fn clocks_stay_exact_with_forks_and_void_entries() {
    let mut journal = tangled(3, 40);
    let topic = journal.entries[1].id;
    let key = CAROL.key();
    let carol_last = journal
        .entries
        .iter()
        .filter(|e| e.envelope.signer == key.public_key())
        .max_by_key(|e| e.envelope.seq)
        .unwrap()
        .clone();
    let next = carol_last.envelope.seq + 1;
    let prev = Some(carol_last.id);
    // Two entries with the same number: a fork, so both are void links.
    let one = journal.add_custom(CAROL, &key, &new_post(topic), &[carol_last.id], next, prev);
    let other = journal.add_custom(CAROL, &key, &new_post(topic), &[carol_last.id], next, prev);
    // Honest people build on each side of the fork.
    journal.add_with_key(BOB, &BOB.key(), &new_post(topic), &[one]);
    journal.add_with_key(DAVE, &DAVE.key(), &new_post(topic), &[other]);
    journal.add_with_key(ERIN, &ERIN.key(), &new_post(topic), &[one, other]);
    let state = journal.build();
    assert_eq!(state.forks.len(), 1);
    assert!(state.links.contains_key(&one) && state.links.contains_key(&other));
    assert_exact(&journal);
}

#[test]
fn long_chains_flatten_and_stay_exact() {
    // Long enough that clocks are written out in full more than once.
    assert_exact(&tangled(11, 300));
}
