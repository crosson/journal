// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use common::journal::*;
use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::PostRights;
use journal_daemon::sign::{Draft, sign_draft};
use journal_daemon::write::choose_parents;

/// A topic, then 20 posts that each saw only the topic: 20 heads.
fn many_heads() -> (Journal, Id, Vec<Id>) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let posts = (0..20)
        .map(|_| journal.add(BOB, &new_post(topic), &[topic]))
        .collect();
    (journal, topic, posts)
}

#[test]
fn at_most_sixteen_parents() {
    let (journal, _, posts) = many_heads();
    let state = journal.build();
    let parents = choose_parents(&state, &journal.entries, None);
    assert_eq!(parents.len(), 16);
    assert!(parents.iter().all(|p| posts.contains(p)), "only heads");
}

#[test]
fn your_own_last_entry_is_always_a_parent() {
    let (journal, topic, _) = many_heads();
    let state = journal.build();
    // The topic is not a head (every post points at it), but say it was
    // our device's last entry: the chain needs it (SPEC §9.2).
    let parents = choose_parents(&state, &journal.entries, Some(topic));
    assert_eq!(parents.len(), 16);
    assert_eq!(parents[0], topic);
}

#[test]
fn rejected_entries_are_never_parents() {
    let (mut journal, topic, _) = many_heads();
    let spam = journal.add(DAVE, &new_post(topic), &[topic]);
    let state = journal.build();
    assert!(state.rejected.iter().any(|(id, _)| *id == spam));
    let parents = choose_parents(&state, &journal.entries, None);
    assert!(!parents.contains(&spam));
}

#[test]
fn a_new_entry_is_never_older_than_its_parents() {
    let far_future = 4_000_000_000_000_u64;
    let draft = Draft {
        log: None,
        author: None,
        entry_type: "id.inception".to_string(),
        facts: Value::Map(Vec::new()),
        seq: 0,
        prev: None,
        parents: Vec::new(),
        words: None,
        not_before: far_future,
        time: None,
    };
    let key = journal_core::SecretKey::from_bytes(&[9; 32]);
    let signed = sign_draft(draft, &key).unwrap();
    assert_eq!(signed.entry.envelope.ts, far_future);
}
