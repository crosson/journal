// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The store redoes only the index rows a batch touched. After every batch
//! the index must hold exactly what a fresh full fill would.

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/dump.rs"]
mod dump;

use std::collections::BTreeSet;

use common::forum::*;
use common::journal::*;
use dump::dump;
use journal_core::SignedEnvelope;
use journal_core::journal::{PostRights, Role};
use journal_store::{BodyVerdict, Index, JournalStore};

fn start(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    let genesis = &journal.entries[0];
    let hash = genesis.envelope.body_hash.unwrap();
    JournalStore::create(
        &dir.path().join("journal"),
        genesis,
        &journal.bodies[&hash],
        &journal.identities,
        &BTreeSet::new(),
    )
    .unwrap()
}

fn bodies_of(journal: &Journal, entries: &[SignedEnvelope]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect()
}

/// The index as a full fill from the store's view would make it.
fn fresh_dump(store: &JournalStore, dir: &tempfile::TempDir) -> Vec<String> {
    let mut index = Index::create(&dir.path().join("fresh.sqlite")).unwrap();
    index.fill(&store.view()).unwrap();
    dump(&index)
}

/// Feed the journal in random batches, bodies apart from their entries.
fn feed(journal: &Journal, seed: u64) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(journal, &dir);
    let mut dice = Dice(seed ^ 0x1de7);
    let mut rest: Vec<SignedEnvelope> = journal.entries[1..].to_vec();
    for i in (1..rest.len()).rev() {
        rest.swap(i, dice.roll(i + 1));
    }
    let mut held: Vec<Vec<u8>> = bodies_of(journal, &rest);
    let mut step = 0;
    while !rest.is_empty() || !held.is_empty() {
        step += 1;
        let take = (1 + dice.roll(6)).min(rest.len());
        let batch: Vec<SignedEnvelope> = rest.drain(..take).collect();
        let mut bodies = Vec::new();
        for _ in 0..1 + dice.roll(4) {
            if !held.is_empty() {
                bodies.push(held.swap_remove(dice.roll(held.len())));
            }
        }
        let result = store
            .add_batch(&batch, &bodies, &journal.identities)
            .unwrap();
        // Bodies nobody wanted yet come again later, unless nothing can
        // still want them.
        for (bytes, verdict) in bodies.into_iter().zip(result.bodies) {
            if verdict == BodyVerdict::Unwanted && !rest.is_empty() {
                held.push(bytes);
            }
        }
        let fresh = fresh_dump(&store, &dir);
        assert_eq!(dump(store.index()), fresh, "seed {seed} step {step}");
    }
}

#[test]
fn the_index_matches_a_full_fill_after_every_batch() {
    // Slow in debug builds; `cargo test --release` tries many more.
    let seeds = if cfg!(debug_assertions) { 0..2 } else { 0..40 };
    for seed in seeds {
        let size = 40 + (seed as usize % 3) * 40;
        feed(&busy_forum(seed, size), seed);
        feed(&mixed_forum(seed, size), seed);
    }
}

#[test]
fn an_old_mod_action_is_redone_when_its_mod_steps_down() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let made_mod = journal.add(ALICE, &grant_mod(CAROL), &[carol]);
    let post = journal.add(ALICE, &new_post(topic), &[made_mod]);
    let hidden = journal.add(CAROL, &hide(post, true), &[post]);
    journal.add(CAROL, &step_down(CAROL, Role::Mod), &[hidden]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = start(&journal, &dir);
    for entry in &journal.entries[1..] {
        let bodies = bodies_of(&journal, std::slice::from_ref(entry));
        store
            .add_batch(std::slice::from_ref(entry), &bodies, &journal.identities)
            .unwrap();
        assert_eq!(dump(store.index()), fresh_dump(&store, &dir));
    }
}
