// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! How fast a full check is (PLAN.md Step 5b). These are ignored by
//! default; run them with:
//!
//! ```text
//! cargo test --release -p journal-core --test speed -- --ignored --nocapture
//! ```

mod common;

use std::time::Instant;

use common::journal::*;
use journal_core::identity::build_identity;
use journal_core::journal::{JournalChecker, PostRights};

/// A forum where six people write `n` entries, one device each: posts,
/// comments on the latest post, some stars, and now and then a hide.
fn forum(n: usize) -> Journal {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    for (i, who) in [CAROL, DAVE, ERIN, MALLORY].iter().enumerate() {
        let n = i as u8 + 1;
        let invite = journal.add_with_key(ALICE, &ALICE.key(), &new_invite(n, 1), &[last]);
        let admit = admit_with(journal.id(), invite, n, *who);
        last = journal.add_with_key(*who, &who.key(), &admit, &[invite]);
    }
    let everyone = [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY];
    let mut post = topic;
    for i in 0..n {
        let who = everyone[i % everyone.len()];
        let key = who.key();
        last = match i % 10 {
            0 | 5 => {
                post = journal.add_with_key(who, &key, &new_post(topic), &[last]);
                post
            }
            7 => journal.add_with_key(who, &key, &star(post, true), &[last]),
            9 if i % 50 == 9 => {
                journal.add_with_key(ALICE, &ALICE.key(), &hide(post, true), &[last])
            }
            _ => journal.add_with_key(who, &key, &comment(post), &[last]),
        };
    }
    journal
}

#[test]
#[ignore]
fn full_check_time() {
    for n in [250usize, 500, 1000, 2000] {
        let journal = forum(n);
        let start = Instant::now();
        let state = journal.build();
        let took = start.elapsed();
        assert!(state.rejected.is_empty(), "{:?}", state.rejected.first());
        println!(
            "entries {:>6}: full check {:>9.1} ms",
            journal.entries.len(),
            took.as_secs_f64() * 1000.0
        );
    }
}

/// A forum where `people` members each joined by invite, then wrote `n`
/// entries between them.
fn big_forum(people: u8, n: usize) -> Journal {
    let mut journal = Journal::with_knobs({
        let mut k = knobs();
        k.probation_posts = 0;
        k.invite_quota = 255;
        k
    });
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    let mut members = vec![ALICE, BOB];
    for k in 0..people {
        let who = Person(10 + k);
        journal
            .identities
            .insert(who.id(), build_identity(&who.id(), &who.log()).unwrap());
        let invite = journal.add_with_key(ALICE, &ALICE.key(), &new_invite(k, 1), &[last]);
        let admit = admit_with(journal.id(), invite, k, who);
        last = journal.add_with_key(who, &who.key(), &admit, &[invite]);
        members.push(who);
    }
    let mut post = topic;
    for i in 0..n {
        let who = members[i % members.len()];
        last = if i % 5 == 0 {
            post = journal.add_with_key(who, &who.key(), &new_post(topic), &[last]);
            post
        } else {
            journal.add_with_key(who, &who.key(), &comment(post), &[last])
        };
    }
    journal
}

#[test]
#[ignore]
fn many_members_time() {
    for n in [1000usize, 2000, 4000] {
        let journal = big_forum(150, n);
        let start = Instant::now();
        let state = journal.build();
        let took = start.elapsed();
        assert!(state.rejected.is_empty(), "{:?}", state.rejected.first());
        assert!(state.not_placed.is_empty());
        println!(
            "150 members, entries {:>6}: full check {:>9.1} ms",
            journal.entries.len(),
            took.as_secs_f64() * 1000.0
        );
    }
}

/// PLAN.md Step 5b goal: a big journal opens in seconds and takes a new
/// entry in milliseconds.
#[test]
#[ignore]
fn new_entry_time() {
    let mut journal = forum(100_000);
    let start = Instant::now();
    let mut checker = JournalChecker::new(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap();
    println!(
        "entries {:>6}: open {:>7.0} ms",
        journal.entries.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    let topic = journal.entries[1].id;
    let mut last = journal.entries.last().unwrap().id;
    let rounds = 200;
    let start = Instant::now();
    for i in 0..rounds {
        let who = [ALICE, BOB, CAROL, DAVE][i % 4];
        last = journal.add_with_key(who, &who.key(), &new_post(topic), &[last]);
        let entry = journal.entries.last().unwrap().clone();
        checker
            .add(&[entry], &[], &journal.bodies, &journal.identities)
            .unwrap();
    }
    let each = start.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
    println!(
        "one new entry: {each:.2} ms, full checks {}",
        checker.full_checks()
    );
    assert_eq!(checker.full_checks(), 1);
}
