// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Redoing only the touched rows must give the same view as building the
//! whole view again, after every batch.

mod common;

use common::forum::*;
use common::journal::*;
use journal_core::journal::{
    Bodies, JournalChecker, JournalView, PostRights, Sweep, Touched, Viewer, view_journal,
};
use journal_core::{Id, SignedEnvelope};

/// Put `row` in place of whatever `list` had for `id`, keeping ID order.
fn replace<T: Clone>(list: &mut Vec<T>, id: &Id, row: Option<T>, key: impl Fn(&T) -> Id) {
    list.retain(|item| key(item) != *id);
    if let Some(row) = row {
        let at = list.partition_point(|item| key(item) < *id);
        list.insert(at, row);
    }
}

/// Redo only the touched rows of `view`. Returns true if it was everything.
fn patch(view: &mut JournalView, viewer: &Viewer, touched: &Touched) -> bool {
    let (entries, members, topics) = match touched {
        Touched::Everything => return true,
        Touched::Rows {
            entries,
            members,
            topics,
        } => (entries, members, topics),
    };
    for id in entries {
        replace(&mut view.posts, id, viewer.post(id), |p| p.id);
        replace(&mut view.comments, id, viewer.comment(id), |c| c.id);
        replace(&mut view.mod_log, id, viewer.mod_action(id), |a| a.id);
    }
    for id in members {
        replace(&mut view.members, id, viewer.member(id), |m| m.identity);
    }
    for id in topics {
        replace(&mut view.topics, id, viewer.topic(id), |t| t.id);
    }
    false
}

/// Feed the journal in random batches, holding back some bodies. Returns
/// how many batches needed everything redone.
fn feed(journal: &Journal, seed: u64) -> (usize, usize) {
    let mut dice = Dice(seed ^ 0x70c4);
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
    checker.take_changes();
    let mut view = view_journal(checker.state(), &known, &bodies);
    let (mut everything, mut batches) = (0, 0);
    while !rest.is_empty() || !held.is_empty() {
        batches += 1;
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
        let changes = checker.take_changes();
        let viewer = Viewer::new(checker.state(), checker.entries(), &bodies);
        let touched = viewer.touched(&changes, &view.members);
        let fresh = view_journal(checker.state(), &known, &bodies);
        if patch(&mut view, &viewer, &touched) {
            everything += 1;
            view = fresh;
        } else {
            assert_eq!(view, fresh, "seed {seed} batch {batches}");
        }
    }
    (everything, batches)
}

#[test]
fn touched_rows_match_the_full_view_after_every_batch() {
    let (mut everything, mut batches) = (0, 0);
    // Slow in debug builds; `cargo test --release` tries many more.
    let seeds = if cfg!(debug_assertions) { 0..4 } else { 0..200 };
    for seed in seeds {
        let size = 40 + (seed as usize % 3) * 40;
        for journal in [busy_forum(seed, size), mixed_forum(seed, size)] {
            let (e, b) = feed(&journal, seed);
            everything += e;
            batches += b;
        }
    }
    // Most batches should redo only a few rows.
    println!("everything redone {everything} of {batches} batches");
    assert!(everything * 2 < batches);
}

#[test]
fn a_new_comment_touches_only_itself_and_its_post() {
    let mut journal = busy_forum(3, 0);
    let topic = journal.entries[1].id;
    let last = journal.entries.last().unwrap().id;
    let post = journal.add(ALICE, &new_post(topic), &[last]);
    let mut more = journal.clone();
    let reply = more.add(BOB, &comment(post), &[post]);
    let mut checker = JournalChecker::new(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap();
    let before = view_journal(checker.state(), &journal.entries, &journal.bodies);
    checker.take_changes();
    let new = &more.entries[journal.entries.len()..];
    checker
        .add(new, &[], &more.bodies, &more.identities)
        .unwrap();
    let changes = checker.take_changes();
    let viewer = Viewer::new(checker.state(), checker.entries(), &more.bodies);
    let expected = Touched::Rows {
        entries: [post, reply].into_iter().collect(),
        members: Default::default(),
        topics: Default::default(),
    };
    assert_eq!(viewer.touched(&changes, &before.members), expected);
}

/// Feed `more` after `journal`, split where `cuts` says, checking the
/// patched view after each batch. Fails if any batch redid everything.
fn feed_in_batches(journal: &Journal, more: &Journal, cuts: &[usize]) {
    let mut checker = JournalChecker::new(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap();
    checker.take_changes();
    let mut view = view_journal(checker.state(), &journal.entries, &journal.bodies);
    let mut from = journal.entries.len();
    for &to in cuts.iter().chain([&more.entries.len()]) {
        checker
            .add(&more.entries[from..to], &[], &more.bodies, &more.identities)
            .unwrap();
        let changes = checker.take_changes();
        let known = &more.entries[..to];
        let viewer = Viewer::new(checker.state(), checker.entries(), &more.bodies);
        let touched = viewer.touched(&changes, &view.members);
        assert!(!patch(&mut view, &viewer, &touched), "batch to {to}");
        assert_eq!(view, view_journal(checker.state(), known, &more.bodies));
        from = to;
    }
}

/// Alice's forum with Dave as a member. Returns (journal, topic, last).
fn with_dave(journal: Journal) -> (Journal, Id, Id) {
    let mut journal = journal;
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    (journal, topic, dave)
}

#[test]
fn approved_posts_graduate_their_author() {
    let (mut journal, topic, mut last) = with_dave(Journal::new());
    let mut posts = Vec::new();
    for _ in 0..3 {
        last = journal.add(DAVE, &new_post(topic), &[last]);
        posts.push(last);
    }
    last = journal.add(DAVE, &star(posts[0], true), &[last]);
    let mut more = journal.clone();
    for post in &posts {
        last = more.add(ALICE, &approve(*post), &[last]);
    }
    let state = more.build();
    let dave = state.members_at(&state.everything());
    assert!(dave.iter().any(|m| m.identity == DAVE.id() && m.graduated));
    let start = journal.entries.len();
    feed_in_batches(&journal, &more, &[start + 1, start + 2]);
}

#[test]
fn a_sweep_touches_the_old_posts_it_hides() {
    let (mut journal, topic, last) = with_dave(Journal::without_probation());
    let post = journal.add(DAVE, &new_post(topic), &[last]);
    let mut more = journal.clone();
    more.add(ALICE, &revoke_with_sweep(DAVE, Sweep::Hide, false), &[post]);
    feed_in_batches(&journal, &more, &[]);
}

#[test]
fn a_member_back_in_the_same_batch_is_still_touched() {
    let (mut journal, topic, last) = with_dave(Journal::without_probation());
    let post = journal.add(DAVE, &new_post(topic), &[last]);
    let mut more = journal.clone();
    let revoke = more.add(ALICE, &revoke_with_sweep(DAVE, Sweep::Hide, false), &[post]);
    let invite = more.add(ALICE, &new_invite(2, 1), &[revoke]);
    more.add(DAVE, &admit_with(more.id(), invite, 2, DAVE), &[invite]);
    feed_in_batches(&journal, &more, &[]);
}
