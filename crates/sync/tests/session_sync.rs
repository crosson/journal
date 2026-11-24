// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Two peers sync a journal and end up the same.

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::cmp::Reverse;
use std::collections::BTreeSet;

use common::forum::*;
use common::journal::*;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_store::JournalStore;
use journal_sync::session::{Local, Session};
use journal_sync::wire::{Message, Part};
use peers::*;

fn ids(entries: &[SignedEnvelope]) -> BTreeSet<Id> {
    entries.iter().map(|e| e.id).collect()
}

/// What a store holds, to compare two peers.
fn holds(store: &JournalStore) -> (BTreeSet<Id>, BTreeSet<Id>) {
    (ids(store.placed()), ids(store.waiting()))
}

fn same_as(a: &Local, b: &Local, what: &str) {
    let ((a_placed, a_waiting), (b_placed, b_waiting)) = (holds(&a.store), holds(&b.store));
    let only = |x: &BTreeSet<Id>, y: &BTreeSet<Id>, s: &JournalStore| -> Vec<String> {
        x.difference(y)
            .take(3)
            .map(|id| {
                s.envelope(id)
                    .map_or("?".into(), |e| e.envelope.entry_type.clone())
            })
            .collect()
    };
    assert!(
        a_placed == b_placed && a_waiting == b_waiting,
        "{what}: placed {} vs {}, waiting {} vs {}; placed only here {:?}, only there {:?}; waiting only here {:?}",
        a_placed.len(),
        b_placed.len(),
        a_waiting.len(),
        b_waiting.len(),
        only(&a_placed, &b_placed, &a.store),
        only(&b_placed, &a_placed, &b.store),
        only(&a_waiting, &b_waiting, &a.store),
    );
    assert_eq!(a.store.view(), b.store.view(), "{what}: view");
}

/// Split a journal across two peers, sync them, and compare both with a
/// peer that had everything from the start.
fn split_and_sync(journal: &Journal, seed: u64) {
    let mut dice = Dice(seed ^ 0x5717);
    let (mut for_a, mut for_b) = (Vec::new(), Vec::new());
    for entry in &journal.entries[1..] {
        match dice.roll(3) {
            0 => for_a.push(entry.clone()),
            1 => for_b.push(entry.clone()),
            _ => {
                for_a.push(entry.clone());
                for_b.push(entry.clone());
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut a = peer(journal, &for_a, &EVERYONE, &dir.path().join("a"));
    let mut b = peer(journal, &for_b, &EVERYONE, &dir.path().join("b"));
    let truth = peer(
        journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("t"),
    );
    run(&mut a, &mut b, |_, _| {}).unwrap();
    same_as(&a, &truth, &format!("seed {seed}, opener"));
    same_as(&b, &truth, &format!("seed {seed}, answerer"));
}

#[test]
fn two_peers_end_up_the_same() {
    // Slow in debug builds; `cargo test --release` tries many more.
    let seeds = if cfg!(debug_assertions) { 0..1 } else { 0..30 };
    for seed in seeds {
        split_and_sync(&busy_forum(seed, 60), seed);
        split_and_sync(&mixed_forum(seed, 60), seed);
    }
}

#[test]
fn syncing_again_sends_nothing_new() {
    let journal = mixed_forum(5, 40);
    let dir = tempfile::tempdir().unwrap();
    let mut a = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    );
    let mut b = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("b"),
    );
    let mut sent = Vec::new();
    run(&mut a, &mut b, |_, message| sent.push(message.clone())).unwrap();
    let moved = sent.iter().any(|m| {
        matches!(
            m,
            Message::Entries { .. } | Message::Bodies { .. } | Message::Want { .. }
        )
    });
    assert!(!moved, "{sent:?}");
}

/// Which bodies come first (SPEC §14.3), from the asker's side.
fn rank(store: &JournalStore, id: &Id) -> (u8, Reverse<u64>) {
    let entry = store.envelope(id).unwrap();
    let rank = match entry.envelope.entry_type.as_str() {
        "post.create" => 1,
        "comment.create" | "content.edit" => 2,
        _ => 0,
    };
    (rank, Reverse(entry.envelope.ts))
}

#[test]
fn a_new_member_gets_logs_then_bodies_in_order() {
    let journal = mixed_forum(11, 120);
    let dir = tempfile::tempdir().unwrap();
    let mut full = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    );
    let mut new = peer(&journal, &[], &[ALICE], &dir.path().join("b"));
    // Each batch of body requests, in the order they were sent.
    let mut batches: Vec<Vec<Id>> = Vec::new();
    let mut logs_asked = false;
    let mut last_to = None;
    run(&mut new, &mut full, |to, message| {
        if let Message::WantLog { .. } = message {
            assert!(batches.is_empty(), "logs come before bodies");
            logs_asked = true;
        }
        if let Message::Want {
            part: Part::Body,
            ids,
        } = message
        {
            if last_to != Some((to, true)) {
                batches.push(Vec::new());
            }
            batches.last_mut().unwrap().extend(ids.iter());
        }
        let is_body_want = matches!(
            message,
            Message::Want {
                part: Part::Body,
                ..
            }
        );
        last_to = Some((to, is_body_want));
    })
    .unwrap();
    assert!(logs_asked);
    same_as(&new, &full, "new member");
    let first = &batches[0];
    let ranks: Vec<_> = first.iter().map(|id| rank(&new.store, id)).collect();
    let mut sorted = ranks.clone();
    sorted.sort();
    assert_eq!(
        ranks, sorted,
        "non-content, then posts, then comments; newest first"
    );
    assert!(
        ranks.iter().any(|(r, _)| *r == 1),
        "posts are in the first batch"
    );
}

#[test]
fn an_entry_we_refused_is_not_fetched_again() {
    // Carol's reply is fine until a revoke of Dave that never saw his post
    // makes the post void; then the reply fails.
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    let post = journal.add(DAVE, &new_post(topic), &[dave]);
    let reply = journal.add(CAROL, &comment(post), &[post]);
    journal.add(ALICE, &revoke_member(DAVE, false), &[dave]);
    let dir = tempfile::tempdir().unwrap();
    let mut a = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    );
    assert!(a.store.refused().iter().any(|e| e.id == reply));
    let without_revoke = &journal.entries[1..journal.entries.len() - 1];
    let mut b = peer(&journal, without_revoke, &EVERYONE, &dir.path().join("b"));
    assert!(b.store.placed().iter().any(|e| e.id == reply));
    run(&mut a, &mut b, |to, message| {
        if let (To::Answerer, Message::Want { ids, .. }) = (to, message) {
            assert!(!ids.contains(&reply), "asked again for an entry we refused");
        }
    })
    .unwrap();
    assert!(b.store.refused().iter().any(|e| e.id == reply));
}

#[test]
fn peers_are_shared_but_never_your_own() {
    let journal = busy_forum(6, 10);
    let dir = tempfile::tempdir().unwrap();
    let mut a = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("a"),
    );
    let mut b = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("b"),
    );
    let (carol_node, dave_node) = ([0xc0; 32], [0xd0; 32]);
    a.peers.add(carol_node, None);
    a.peers.add(ANSWERER_NODE, None);
    b.peers.add(dave_node, None);
    b.peers.add(OPENER_NODE, None);
    let mut sent = Vec::new();
    run(&mut a, &mut b, |to, message| {
        if let Message::Peers { nodes } = message {
            sent.push((to, nodes.clone()));
        }
    })
    .unwrap();
    assert_eq!(sent.len(), 2, "one each way");
    for (to, nodes) in &sent {
        let receiver = if *to == To::Answerer {
            ANSWERER_NODE
        } else {
            OPENER_NODE
        };
        assert!(!nodes.contains(&receiver), "never tell them their own node");
    }
    let a_knows = a.peers.ids();
    let b_knows = b.peers.ids();
    assert!(a_knows.contains(&dave_node) && a_knows.contains(&ANSWERER_NODE));
    assert!(b_knows.contains(&carol_node) && b_knows.contains(&OPENER_NODE));
    assert!(!a_knows.contains(&OPENER_NODE), "never our own node");
    assert!(!b_knows.contains(&ANSWERER_NODE), "never our own node");
}

#[test]
fn a_peers_message_naming_us_is_not_taken() {
    let journal = busy_forum(6, 10);
    let dir = tempfile::tempdir().unwrap();
    let mut b = peer(&journal, &journal.entries[1..], &EVERYONE, dir.path());
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let messages = vec![
        Message::Hello { versions: vec![1] },
        Message::Subscribe {
            journal: journal.id(),
        },
        Message::Peers {
            nodes: vec![ANSWERER_NODE, [0xee; 32]],
        },
    ];
    talk(&mut session, &mut b, messages).unwrap();
    let knows = b.peers.ids();
    assert!(knows.contains(&[0xee; 32]));
    assert!(!knows.contains(&ANSWERER_NODE));
}
