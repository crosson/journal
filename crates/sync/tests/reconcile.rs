// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use journal_core::Id;
use journal_sync::reconcile::*;
use journal_sync::wire::{MAX_RECONCILE_BYTES, Message, decode_message, encode_frame};

/// A tiny random number maker, so each run is the same.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }
}

/// An envelope's claimed time is part of it, so both sides see the same one.
fn item(n: u64) -> (u64, Id) {
    (
        n.wrapping_mul(7919) % 1_000_000,
        Id::hash_of(&n.to_be_bytes()),
    )
}

/// Send bytes through a real wire message, as a connection would.
fn over_the_wire(data: Vec<u8>) -> Vec<u8> {
    assert!(data.len() <= MAX_RECONCILE_BYTES);
    let frame = encode_frame(&Message::Reconcile { data }).unwrap();
    match decode_message(&frame[4..]).unwrap() {
        Message::Reconcile { data } => data,
        other => panic!("wrong message {other:?}"),
    }
}

/// Reconcile A (initiator) with B. Returns (A needs, A has), and rounds.
fn run(a: &[(u64, Id)], b: &[(u64, Id)]) -> (BTreeSet<Id>, BTreeSet<Id>, usize) {
    let (mut initiator, first) = Initiator::start(a).unwrap();
    let mut responder = Responder::new(b).unwrap();
    let mut message = over_the_wire(first);
    let mut rounds = 0;
    loop {
        rounds += 1;
        let reply = over_the_wire(responder.answer(&message).unwrap());
        match initiator.step(&reply).unwrap() {
            Step::Send(next) => message = over_the_wire(next),
            Step::Done => break,
        }
    }
    let need = initiator.need().unwrap().into_iter().collect();
    let have = initiator.have().unwrap().into_iter().collect();
    (need, have, rounds)
}

fn ids(items: &[(u64, Id)]) -> BTreeSet<Id> {
    items.iter().map(|(_, id)| *id).collect()
}

#[test]
fn each_side_learns_exactly_what_differs() {
    let sizes = [
        (0, 0, 0),
        (5, 0, 0),
        (0, 5, 0),
        (0, 0, 7),
        (100, 3, 4),
        (2000, 300, 10),
    ];
    for (case, (shared, only_a, only_b)) in sizes.into_iter().enumerate() {
        let both: Vec<_> = (0..shared).map(item).collect();
        let a_only: Vec<_> = (shared..shared + only_a).map(item).collect();
        let b_only: Vec<_> = (shared + only_a..shared + only_a + only_b)
            .map(item)
            .collect();
        let a: Vec<_> = both.iter().chain(&a_only).copied().collect();
        let b: Vec<_> = both.iter().chain(&b_only).copied().collect();
        let (need, have, _) = run(&a, &b);
        assert_eq!(need, ids(&b_only), "need, case {case}");
        assert_eq!(have, ids(&a_only), "have, case {case}");
    }
}

#[test]
fn big_sets_stay_under_the_message_cap() {
    let a: Vec<_> = (0..100_000).map(item).collect();
    let b: Vec<_> = (50_000..150_000).map(item).collect();
    let (need, have, rounds) = run(&a, &b);
    assert_eq!(need.len(), 50_000);
    assert_eq!(have.len(), 50_000);
    assert!(rounds < MAX_ROUNDS, "{rounds} rounds");
}

#[test]
fn duplicates_in_our_own_list_are_harmless() {
    let one = (5, Id::hash_of(b"one"));
    let (need, have, _) = run(&[one, one], &[one]);
    assert!(need.is_empty() && have.is_empty());
}

#[test]
fn garbage_from_a_peer_is_an_error_not_a_crash() {
    let mut dice = Dice(7);
    let items: Vec<_> = (0..500).map(item).collect();
    for len in 0..2000usize {
        let junk: Vec<u8> = (0..len % 300).map(|_| dice.roll(256) as u8).collect();
        let mut responder = Responder::new(&items).unwrap();
        let _ = responder.answer(&junk);
        let (mut initiator, _) = Initiator::start(&items).unwrap();
        if initiator.step(&junk).is_ok() {
            let _ = initiator.need();
        }
    }
}

#[test]
fn a_peer_cannot_keep_us_going_forever() {
    let items: Vec<_> = (0..50).map(item).collect();
    let (_, first) = Initiator::start(&items).unwrap();
    let mut responder = Responder::new(&items).unwrap();
    for _ in 0..MAX_ROUNDS {
        responder.answer(&first).unwrap();
    }
    assert_eq!(responder.answer(&first), Err(ReconcileError::TooManyRounds));
}

#[test]
fn a_peer_cannot_keep_the_initiator_going_forever() {
    let a: Vec<_> = (0..300).map(item).collect();
    let b: Vec<_> = (200..500).map(item).collect();
    let (mut initiator, first) = Initiator::start(&a).unwrap();
    let reply = Responder::new(&b).unwrap().answer(&first).unwrap();
    let mut last = None;
    for _ in 0..MAX_ROUNDS {
        last = Some(initiator.step(&reply));
    }
    assert_eq!(last, Some(Err(ReconcileError::TooManyRounds)));
}

/// Negentropy with the crate's own storage, as older versions used.
fn plain(
    items: &[(u64, Id)],
) -> negentropy::Negentropy<'static, negentropy::NegentropyStorageVector> {
    let mut storage = negentropy::NegentropyStorageVector::new();
    for (time, id) in items {
        let digest = negentropy::Id::from_byte_array(*id.digest());
        storage.insert(*time, digest).unwrap();
    }
    storage.seal().unwrap();
    let limit = (MAX_RECONCILE_BYTES / 2) as u64;
    negentropy::Negentropy::owned(storage, limit).unwrap()
}

#[test]
fn the_shared_list_sends_what_the_plain_one_did() {
    // Peers on older versions use the crate's own storage, so every
    // message must be the same, byte for byte, both ways.
    let mut dice = Dice(42);
    let mut a: Vec<_> = (0..30_000).map(item).collect();
    let mut b: Vec<_> = (10_000..40_000).map(item).collect();
    for list in [&mut a, &mut b] {
        for i in (1..list.len()).rev() {
            list.swap(i, dice.roll(i as u64 + 1) as usize);
        }
    }
    a.push(a[7]);
    let (mut ours, first) = Initiator::start(&a).unwrap();
    let mut theirs = plain(&a);
    assert_eq!(first, theirs.initiate().unwrap(), "first message");
    let mut our_answer = Responder::new(&b).unwrap();
    let mut their_answer = plain(&b);
    let (mut have, mut need) = (Vec::new(), Vec::new());
    let mut message = first;
    loop {
        let reply = our_answer.answer(&message).unwrap();
        assert_eq!(reply, their_answer.reconcile(&message).unwrap(), "reply");
        let next = theirs
            .reconcile_with_ids(&reply, &mut have, &mut need)
            .unwrap();
        match (ours.step(&reply).unwrap(), next) {
            (Step::Send(mine), Some(plain)) => {
                assert_eq!(mine, plain, "next message");
                message = mine;
            }
            (Step::Done, None) => break,
            (mine, plain) => panic!("one side ended early: {mine:?} {plain:?}"),
        }
    }
    assert_eq!(ours.need().unwrap().len(), need.len());
    assert_eq!(ours.have().unwrap().len(), have.len());
}
