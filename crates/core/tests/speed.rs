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
use journal_core::journal::PostRights;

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
