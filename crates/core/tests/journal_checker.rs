// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The checker judges only what is new when it can. After every batch it
//! must give the same answer as a full `build_journal`.

mod common;

use std::collections::BTreeMap;

use common::journal::*;
use common::same::*;
use journal_core::journal::{Bodies, JournalChecker, PostRights, build_journal};
use journal_core::{Id, SignedEnvelope};

/// A tiny random number maker, so each run is the same.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % below
    }
}

/// A busy forum: posts, comments, stars, hides, deletes, and now and then a
/// member removed, a mod removed, someone leaving, or a stolen key forking.
/// People build on random recent entries, so much happens concurrently.
fn busy_forum(seed: u64, n: usize) -> Journal {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    for (i, who) in [CAROL, DAVE, ERIN, MALLORY].iter().enumerate() {
        let k = i as u8 + 1;
        let invite = journal.add(ALICE, &new_invite(k, 1), &[last]);
        last = journal.add(*who, &admit_with(journal.id(), invite, k, *who), &[invite]);
    }
    last = journal.add(ALICE, &grant_mod(CAROL), &[last]);
    let everyone = [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY];
    let mut dice = Dice(seed);
    let mut placed = vec![last];
    let mut posts: Vec<Id> = vec![];
    for i in 0..n {
        let who = everyone[dice.roll(everyone.len())];
        let back = placed.len().min(6);
        let mut parents = vec![placed[placed.len() - 1 - dice.roll(back)]];
        let add_parent = |p: Id, parents: &mut Vec<Id>| {
            if !parents.contains(&p) {
                parents.push(p);
            }
        };
        let post = (!posts.is_empty()).then(|| posts[dice.roll(posts.len())]);
        let id = match (dice.roll(40), post) {
            (0, _) => journal.add(
                ALICE,
                &revoke_member(everyone[3 + dice.roll(3)], false),
                &parents,
            ),
            (1, _) => journal.add(BOB, &remove_mod(CAROL), &parents),
            (2, _) => journal.add(everyone[2 + dice.roll(4)], &leave(), &parents),
            (3, _) => fork(&mut journal, &mut dice, &parents, i),
            (4..=6, Some(post)) => {
                add_parent(post, &mut parents);
                let mod_person = [ALICE, CAROL][dice.roll(2)];
                journal.add(mod_person, &hide(post, true), &parents)
            }
            (7, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add(who, &delete(post), &parents)
            }
            (8..=11, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add(who, &star(post, true), &parents)
            }
            (12..=23, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add_with_words(who, &comment(post), &parents, &i.to_string())
            }
            _ => {
                let id = journal.add_with_words(who, &new_post(topic), &parents, &i.to_string());
                posts.push(id);
                id
            }
        };
        placed.push(id);
    }
    journal
}

/// Two entries with one number from one of Dave's devices.
fn fork(journal: &mut Journal, dice: &mut Dice, parents: &[Id], i: usize) -> Id {
    let key = DAVE.key();
    let mine: Vec<&SignedEnvelope> = journal
        .entries
        .iter()
        .filter(|e| e.envelope.signer == key.public_key())
        .collect();
    let topic = journal.entries[1].id;
    let Some(last) = mine
        .iter()
        .max_by_key(|e| e.envelope.seq)
        .map(|e| (e.id, e.envelope.seq))
    else {
        return journal.add(DAVE, &new_post(topic), parents);
    };
    let (prev, seq) = if dice.roll(2) == 0 {
        last
    } else {
        (last.0, last.1)
    };
    let mut with_prev = parents.to_vec();
    if !with_prev.contains(&prev) {
        with_prev.push(prev);
    }
    let words = format!("fork {i}");
    let facts = new_post(topic);
    let content = words_for(&facts, &words);
    journal.add_custom_with_content(DAVE, &key, &facts, &with_prev, (seq, Some(prev)), content)
}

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
