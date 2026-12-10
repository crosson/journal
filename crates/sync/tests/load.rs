// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What one sync costs a seed that holds a big journal (PLAN.md 10G).
//! Ignored by default. See TESTING.md for how to run it.
//!
//! The seed holds the journal lock while it handles each message, so the
//! seed's time is also how long other work on that journal must wait.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use common::forum::steady_forum;
use common::journal::*;
use journal_core::SignedEnvelope;
use journal_sync::reconcile::Responder;
use journal_sync::session::{Local, Session};
use journal_sync::wire::{Message, encode_frame};
use peers::*;

const ENTRIES: usize = 100_000;
/// Repeats of a sync that changes nothing, to get a steady number.
const REPEATS: usize = 20;

/// What one sync cost.
#[derive(Default)]
struct Cost {
    /// Time the seed (the answerer) spent, holding its journal lock.
    seed_ms: f64,
    /// Time the peer that dialed spent.
    opener_ms: f64,
    /// The longest one message held a journal's lock: how long the app,
    /// or other syncs, could be kept waiting.
    longest_ms: f64,
    messages: usize,
    bytes: usize,
    /// Time each side spent, by who handled it and the message kind.
    by_kind: BTreeMap<String, f64>,
}

/// "Reconcile" for `Reconcile { .. }`, and so on.
fn kind(message: &Message) -> String {
    let text = format!("{message:?}");
    text.split([' ', '{', '(']).next().unwrap_or("").to_string()
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// One sync, timing each side's work. Like `peers::run`, but counting.
fn timed_sync(opener: &mut Local, seed: &mut Local) -> Cost {
    let mut cost = Cost::default();
    let start = Instant::now();
    let (mut open_side, first) =
        Session::open(opener.store.id(), nodes(OPENER_NODE, ANSWERER_NODE));
    cost.opener_ms += ms(start);
    let mut seed_side = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let mut queue: VecDeque<(To, Message)> = first.into_iter().map(|m| (To::Answerer, m)).collect();
    while let Some((to, message)) = queue.pop_front() {
        cost.messages += 1;
        cost.bytes += encode_frame(&message).unwrap().len();
        let message = over_the_wire(&message);
        let label = format!("{to:?} handles {}", kind(&message));
        let start = Instant::now();
        let (replies, back) = match to {
            To::Answerer => (seed_side.handle(message, seed).unwrap(), To::Opener),
            To::Opener => (open_side.handle(message, opener).unwrap(), To::Answerer),
        };
        let took = ms(start);
        cost.longest_ms = cost.longest_ms.max(took);
        *cost.by_kind.entry(label).or_default() += took;
        match to {
            To::Answerer => cost.seed_ms += took,
            To::Opener => cost.opener_ms += took,
        }
        queue.extend(replies.into_iter().map(|m| (back, m)));
    }
    assert!(open_side.is_idle() && seed_side.is_idle());
    cost
}

fn report(what: &str, cost: &Cost) {
    println!(
        "{what}: seed {:.1} ms, opener {:.1} ms, longest lock {:.1} ms, {} messages, {} KB",
        cost.seed_ms,
        cost.opener_ms,
        cost.longest_ms,
        cost.messages,
        cost.bytes / 1024
    );
    for (label, took) in &cost.by_kind {
        if *took >= 1.0 {
            println!("    {label}: {took:.1} ms");
        }
    }
}

/// A peer that has all but the last `behind` entries.
fn behind_by(journal: &Journal, behind: usize, dir: &std::path::Path) -> Local {
    let all = &journal.entries[1..];
    let held: &[SignedEnvelope] = &all[..all.len() - behind];
    peer(journal, held, &EVERYONE, dir)
}

#[test]
#[ignore]
fn one_sync_against_a_big_seed() {
    let journal = steady_forum(ENTRIES);
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let mut seed = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("seed"),
    );
    println!(
        "{} entries; seed built in {:.0} ms",
        journal.entries.len(),
        ms(start)
    );

    let start = Instant::now();
    seed.store.sync_items();
    let build_ms = ms(start);
    let start = Instant::now();
    let items = seed.store.sync_items();
    let ready_ms = ms(start);
    let start = Instant::now();
    Responder::ready(items).unwrap();
    println!(
        "ID list: built after a change {build_ms:.1} ms, then ready {ready_ms:.2} ms; \
         start answering {:.1} ms",
        ms(start)
    );

    let mut same = behind_by(&journal, 0, &dir.path().join("same"));
    let mut total = Cost::default();
    for _ in 0..REPEATS {
        let cost = timed_sync(&mut same, &mut seed);
        total.seed_ms += cost.seed_ms;
        total.opener_ms += cost.opener_ms;
        total.longest_ms = total.longest_ms.max(cost.longest_ms);
        total.messages = cost.messages;
        total.bytes = cost.bytes;
        for (label, took) in cost.by_kind {
            *total.by_kind.entry(label).or_default() += took / REPEATS as f64;
        }
    }
    total.seed_ms /= REPEATS as f64;
    total.opener_ms /= REPEATS as f64;
    report("nothing new (mean)", &total);
    println!(
        "one core could answer about {:.0} of those a second",
        1000.0 / total.seed_ms
    );

    for behind in [1, 2, 100, 1000, 10_000] {
        let folder = dir.path().join(format!("behind{behind}"));
        let mut opener = behind_by(&journal, behind, &folder);
        let cost = timed_sync(&mut opener, &mut seed);
        report(&format!("peer behind by {behind}"), &cost);
        assert_eq!(opener.store.placed().len(), seed.store.placed().len());
        drop(opener);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    drop(seed);

    // A seed's normal day: a peer brings it a few new entries in a row.
    for new in [1, 2, 10] {
        let folder = dir.path().join(format!("seed{new}"));
        let mut lagging_seed = behind_by(&journal, new, &folder);
        let cost = timed_sync(&mut same, &mut lagging_seed);
        report(&format!("seed gets {new} new in a row"), &cost);
        assert_eq!(lagging_seed.store.placed().len(), journal.entries.len());
        drop(lagging_seed);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
