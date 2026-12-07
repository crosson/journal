// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Journals not reached yet wait longer after each miss, up to a limit.

use std::time::{Duration, Instant};

use journal_core::Id;
use journal_daemon::links::Link;
use journal_daemon::unreached::{FIRST_WAIT, LONGEST_WAIT, UnreachedList};

fn link(n: u8) -> Link {
    Link {
        journal: Id::hash_of(&[n]),
        secret: None,
        peers: vec![[n; 32]],
        entry: None,
        from: None,
        snapshot: None,
    }
}

/// How long after `now` the journal comes due, to the second.
fn wait_of(list: &UnreachedList, now: Instant) -> Duration {
    for seconds in 0..=LONGEST_WAIT.as_secs() {
        let then = now + Duration::from_secs(seconds);
        if !list.due(then).is_empty() {
            return Duration::from_secs(seconds);
        }
    }
    panic!("never due");
}

#[test]
fn each_miss_waits_twice_as_long_up_to_ten_minutes() {
    let mut list = UnreachedList::default();
    let now = Instant::now();
    let mut waits = Vec::new();
    for _ in 0..10 {
        list.missed(&link(1), None, "no answer".to_string(), now);
        waits.push(wait_of(&list, now));
    }
    let seconds: Vec<u64> = waits.iter().map(Duration::as_secs).collect();
    assert_eq!(seconds, [5, 10, 20, 40, 80, 160, 320, 600, 600, 600]);
    assert_eq!(waits[0], FIRST_WAIT);
    assert_eq!(list.all().len(), 1, "one entry per journal");
}

#[test]
fn a_journal_reached_is_no_longer_tried() {
    let mut list = UnreachedList::default();
    let now = Instant::now();
    list.missed(&link(1), None, "no answer".to_string(), now);
    list.missed(&link(2), None, "no answer".to_string(), now);
    list.remove(&link(1).journal);
    let due = list.due(now + LONGEST_WAIT);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].journal(), link(2).journal);
    assert_eq!(due[0].why, "no answer");
}
