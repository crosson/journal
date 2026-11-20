// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Who to sync with and when: the limits that keep gossip from making us
//! do too much work.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use journal_core::Id;
use journal_sync::live::{Limits, MAX_TRIES, Schedule};

const BOB: [u8; 32] = [2; 32];
const CAROL: [u8; 32] = [3; 32];

fn limits() -> Limits {
    Limits {
        cooldown: Duration::from_secs(10),
        block_for: Duration::from_secs(3600),
    }
}

fn ids(n: u8) -> Vec<Id> {
    (0..n).map(|i| Id::hash_of(&[i])).collect()
}

fn set(list: &[Id]) -> BTreeSet<Id> {
    list.iter().copied().collect()
}

#[test]
fn an_announce_makes_one_sync_due() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &ids(2), t);
    assert_eq!(schedule.due(t), vec![BOB]);
    // Busy until it finishes, however many announces come.
    schedule.announced(BOB, &ids(3), t);
    assert!(schedule.due(t + Duration::from_secs(60)).is_empty());
}

#[test]
fn nothing_new_means_nothing_to_do() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &[], t);
    assert!(schedule.due(t).is_empty());
}

#[test]
fn a_peer_waits_out_the_cooldown() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    schedule.due(t);
    schedule.finished(BOB, &set(&ids(1)), false, t);
    assert!(schedule.due(t + Duration::from_secs(9)).is_empty());
    assert_eq!(schedule.due(t + Duration::from_secs(10)), vec![BOB]);
}

#[test]
fn retries_stop_after_a_few_tries() {
    let mut schedule = Schedule::new(limits());
    let mut t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    let mut syncs = 0;
    loop {
        let due = schedule.due(t);
        if due.is_empty() {
            break;
        }
        syncs += 1;
        // The ID still hasn't come.
        schedule.finished(BOB, &set(&ids(1)), false, t);
        t += Duration::from_secs(10);
    }
    assert_eq!(syncs, usize::from(MAX_TRIES));
}

#[test]
fn what_came_is_not_asked_again() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &ids(2), t);
    schedule.due(t);
    schedule.finished(BOB, &BTreeSet::new(), false, t);
    assert!(schedule.waiting_on(&BOB).is_empty());
    assert!(schedule.due(t + Duration::from_secs(60)).is_empty());
}

#[test]
fn a_peer_that_misbehaves_is_ignored_for_a_while() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    schedule.due(t);
    schedule.finished(BOB, &set(&ids(1)), true, t);
    let later = t + Duration::from_secs(60);
    assert!(schedule.is_blocked(&BOB, later));
    schedule.announced(BOB, &ids(1), later);
    schedule.resync_all();
    assert!(schedule.due(later).is_empty());
    let after = t + Duration::from_secs(3600);
    assert!(!schedule.is_blocked(&BOB, after));
    schedule.announced(BOB, &ids(1), after);
    assert_eq!(schedule.due(after), vec![BOB]);
}

#[test]
fn a_resync_reaches_every_known_peer() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.add_peer(BOB);
    schedule.add_peer(CAROL);
    assert!(schedule.due(t).is_empty());
    schedule.resync_all();
    assert_eq!(schedule.due(t), vec![BOB, CAROL]);
    schedule.finished(BOB, &BTreeSet::new(), false, t);
    schedule.finished(CAROL, &BTreeSet::new(), false, t);
    assert!(schedule.due(t + Duration::from_secs(60)).is_empty());
}

#[test]
fn a_forgotten_peer_is_no_longer_due() {
    let mut schedule = Schedule::new(limits());
    let t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    schedule.set_peers(&[CAROL]);
    schedule.resync_all();
    assert_eq!(schedule.due(t), vec![CAROL]);
}
