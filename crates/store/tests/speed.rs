// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A big journal through the store, end to end (PLAN.md Step 5b). Ignored
//! by default; run it alone, so the memory figure is its own:
//!
//! ```text
//! cargo test --release -p journal-store --test speed -- --ignored --nocapture
//! ```

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::fs;
use std::time::Instant;

use common::forum::steady_forum;
use common::journal::*;
use journal_core::SignedEnvelope;
use journal_store::{JournalStore, Laps};

fn bodies_of(journal: &Journal, entries: &[SignedEnvelope]) -> Vec<Vec<u8>> {
    entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect()
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// The most memory this process has used, in MB (Linux only).
fn peak_mb() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| {
            rest.trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kb| kb / 1024)
}

/// Add one entry and its body, as the app would after writing it.
fn add_one(store: &mut JournalStore, journal: &Journal) -> f64 {
    let entry = journal.entries.last().unwrap().clone();
    let bodies = bodies_of(journal, std::slice::from_ref(&entry));
    let start = Instant::now();
    store
        .add_batch(&[entry], &bodies, &journal.identities)
        .unwrap();
    ms(start)
}

#[test]
#[ignore]
fn big_journal_through_the_store() {
    let mut journal = steady_forum(100_000);
    println!(
        "journal built: {} entries, peak {} MB",
        journal.entries.len(),
        peak_mb()
    );
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("journal");
    let genesis = &journal.entries[0];
    let hash = genesis.envelope.body_hash.unwrap();
    let nobody = BTreeSet::new();
    let mut store = JournalStore::create(
        &folder,
        genesis,
        &journal.bodies[&hash],
        &journal.identities,
        &nobody,
    )
    .unwrap();

    let start = Instant::now();
    for chunk in journal.entries[1..].chunks(1000) {
        let bodies = bodies_of(&journal, chunk);
        store
            .add_batch(chunk, &bodies, &journal.identities)
            .unwrap();
    }
    println!("first load in batches of 1000: {:.0} ms", ms(start));
    assert_eq!(store.placed().len(), journal.entries.len());
    drop(store);

    let start = Instant::now();
    let mut laps = Laps::start();
    let mut store = JournalStore::open_timed(
        &folder,
        &journal.id(),
        &journal.identities,
        &nobody,
        &mut laps,
    )
    .unwrap();
    println!("open: {:.0} ms, peak {} MB", ms(start), peak_mb());
    println!("open parts: {laps}");

    let topic = journal.entries[1].id;
    let mut last = journal.entries.last().unwrap().id;
    let mut post = last;
    let mut times = Vec::new();
    for i in 0..300 {
        let who = [ALICE, BOB, CAROL, DAVE][i % 4];
        let facts = match i % 3 {
            0 => new_post(topic),
            1 => comment(post),
            _ => star(post, true),
        };
        last = journal.add_with_key(who, &who.key(), &facts, &[last]);
        if i % 3 == 0 {
            post = last;
        }
        times.push(add_one(&mut store, &journal));
    }
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "one new entry: mean {mean:.2} ms, median {:.2} ms, worst {:.2} ms",
        times[times.len() / 2],
        times[times.len() - 1]
    );
    println!(
        "peak memory: {} MB (the test's own copy of the journal included)",
        peak_mb()
    );
    assert_eq!(store.placed().len(), journal.entries.len());
}
