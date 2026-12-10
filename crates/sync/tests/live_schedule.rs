// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Who to sync with and when: the limits that keep gossip from making us
//! do too much work.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use journal_core::Id;
use journal_sync::blocks::Blocks;
use journal_sync::live::{Limits, MAX_TRIES, START, Schedule};

const BOB: [u8; 32] = [2; 32];
const CAROL: [u8; 32] = [3; 32];

fn limits() -> Limits {
    Limits {
        cooldown: Duration::from_secs(10),
        retry_after: Duration::from_secs(120),
        max_wait: Duration::from_secs(3600),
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
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let t = Instant::now();
    schedule.announced(BOB, &ids(2), t);
    assert_eq!(schedule.due(t), vec![BOB]);
    // Busy until it finishes, however many announces come.
    schedule.announced(BOB, &ids(3), t);
    assert!(schedule.due(t + Duration::from_secs(60)).is_empty());
}

#[test]
fn nothing_new_means_nothing_to_do() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let t = Instant::now();
    schedule.announced(BOB, &[], t);
    assert!(schedule.due(t).is_empty());
}

#[test]
fn a_peer_waits_out_the_cooldown() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    schedule.due(t);
    schedule.finished(BOB, &set(&ids(1)), false, t);
    assert!(schedule.due(t + Duration::from_secs(9)).is_empty());
    assert_eq!(schedule.due(t + Duration::from_secs(10)), vec![BOB]);
}

#[test]
fn retries_stop_after_a_few_tries() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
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
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let t = Instant::now();
    schedule.announced(BOB, &ids(2), t);
    schedule.due(t);
    schedule.finished(BOB, &BTreeSet::new(), false, t);
    assert!(schedule.waiting_on(&BOB).is_empty());
    assert!(schedule.due(t + Duration::from_secs(60)).is_empty());
}

#[test]
fn a_peer_that_misbehaves_is_ignored_for_a_while() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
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
    let mut schedule = Schedule::new(limits(), Blocks::new());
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
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let t = Instant::now();
    schedule.announced(BOB, &ids(1), t);
    schedule.set_peers(&[CAROL]);
    schedule.resync_all();
    assert_eq!(schedule.due(t), vec![CAROL]);
}

#[test]
fn an_unreachable_peer_waits_longer_each_miss_up_to_an_hour() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    schedule.add_peer(BOB);
    let start = Instant::now();
    let mins = |n: u64| Duration::from_secs(n * 60);
    let waits: Vec<Duration> = [1u8, 2, 3, 4, 5, 6, 7, 50, 255]
        .iter()
        .map(|misses| {
            schedule.missed(BOB, *misses, start);
            schedule.next_try(&BOB).unwrap() - start
        })
        .collect();
    assert_eq!(
        waits,
        [2, 4, 8, 16, 32, 60, 60, 60, 60].map(mins),
        "doubles from 2 minutes, never past an hour"
    );
}

#[test]
fn a_peer_in_its_wait_is_not_due_until_the_wait_ends() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    schedule.add_peer(BOB);
    schedule.add_peer(CAROL);
    let start = Instant::now();
    schedule.missed(BOB, 1, start);
    schedule.resync_all();
    assert_eq!(schedule.due(start), vec![CAROL], "Bob waits");
    schedule.finished(CAROL, &BTreeSet::new(), false, start);
    let later = start + Duration::from_secs(121);
    schedule.resync_all();
    let due = schedule.due(later);
    assert!(due.contains(&BOB), "his wait is over");
    schedule.finished(BOB, &BTreeSet::new(), false, later);
    schedule.reached(&BOB);
    assert_eq!(schedule.next_try(&BOB), None, "reaching him ends the wait");
}

#[test]
fn a_block_in_one_journal_counts_in_all() {
    let blocks = Blocks::new();
    let mut one = Schedule::new(limits(), blocks.clone());
    let mut two = Schedule::new(limits(), blocks);
    let t = Instant::now();
    one.announced(BOB, &ids(1), t);
    one.due(t);
    one.finished(BOB, &set(&ids(1)), true, t);
    two.announced(BOB, &ids(1), t);
    two.add_peer(BOB);
    two.resync_all();
    assert!(two.due(t).is_empty());
    assert!(two.is_blocked(&BOB, t));
}

fn many(n: u8) -> Vec<[u8; 32]> {
    (10..10 + n).map(|i| [i; 32]).collect()
}

#[test]
fn a_timed_resync_picks_the_best_peer_and_two_more() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let peers = many(10);
    schedule.set_peers(&peers);
    schedule.scored(peers[4], true);
    let start = Instant::now();
    for seed in 0..20 {
        // Past the cooldown each time.
        let t = start + Duration::from_secs(11 * seed);
        schedule.resync_some(t, seed);
        let due = schedule.due(t);
        assert_eq!(due.len(), 3, "seed {seed}");
        assert!(due.contains(&peers[4]), "the best one, seed {seed}");
        for peer in due {
            schedule.finished(peer, &BTreeSet::new(), false, t);
        }
    }
}

#[test]
fn a_peer_whose_wait_is_over_is_tried_too() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    let peers = many(10);
    schedule.set_peers(&peers);
    let t = Instant::now();
    schedule.missed(peers[0], 1, t);
    schedule.resync_some(t, 1);
    let due = schedule.due(t);
    assert!(!due.contains(&peers[0]), "still waiting");
    for peer in due {
        schedule.finished(peer, &BTreeSet::new(), false, t);
    }
    let later = t + Duration::from_secs(121);
    schedule.resync_some(later, 1);
    let due = schedule.due(later);
    assert!(due.contains(&peers[0]), "its wait is over");
    assert_eq!(due.len(), 4, "on top of the usual three");
}

#[test]
fn a_blocked_peer_is_never_picked() {
    let blocks = Blocks::new();
    let mut schedule = Schedule::new(limits(), blocks.clone());
    let peers = many(4);
    schedule.set_peers(&peers);
    let t = Instant::now();
    blocks.misbehaved(peers[0], t);
    for seed in 0..20 {
        let t = t + Duration::from_secs(11 * seed);
        schedule.resync_some(t, seed);
        let due = schedule.due(t);
        assert!(!due.contains(&peers[0]), "seed {seed}");
        for peer in due {
            schedule.finished(peer, &BTreeSet::new(), false, t);
        }
    }
}

#[test]
fn a_forgotten_peer_loses_its_score() {
    let mut schedule = Schedule::new(limits(), Blocks::new());
    schedule.set_peers(&[BOB, CAROL]);
    schedule.scored(BOB, true);
    assert!(schedule.score(&BOB) > START);
    schedule.set_peers(&[CAROL]);
    assert_eq!(schedule.score(&BOB), START);
}
