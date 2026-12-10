// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! After a sync, the opener knows whether the peer was up to date: it
//! lacked nothing we had. That moves the peer's score (SPEC §14.2).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use common::forum::*;
use peers::*;

#[test]
fn a_peer_that_lacks_nothing_was_current() {
    let journal = busy_forum(1, 40);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let mut behind = peer(
        &journal,
        &all[..all.len() - 3],
        &EVERYONE,
        &dir.path().join("a"),
    );
    let mut seed = peer(&journal, all, &EVERYONE, &dir.path().join("b"));
    // We are behind; the seed has more than us and lacks nothing.
    let session = run_opener(&mut behind, &mut seed, |_, _| {}).unwrap();
    assert_eq!(session.peer_was_current(), Some(true));
}

#[test]
fn a_peer_that_lacks_something_was_not_current() {
    let journal = busy_forum(2, 40);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let mut ahead = peer(&journal, all, &EVERYONE, &dir.path().join("a"));
    let mut stale = peer(
        &journal,
        &all[..all.len() - 3],
        &EVERYONE,
        &dir.path().join("b"),
    );
    let session = run_opener(&mut ahead, &mut stale, |_, _| {}).unwrap();
    assert_eq!(session.peer_was_current(), Some(false));
}

#[test]
fn before_reconciling_we_do_not_know() {
    let journal = busy_forum(3, 10);
    let nodes = nodes(OPENER_NODE, ANSWERER_NODE);
    let (session, _) = journal_sync::session::Session::open(journal.id(), nodes);
    assert_eq!(session.peer_was_current(), None);
}

#[test]
fn our_waiting_entries_do_not_count() {
    // We hold the newest entry but not its parent, so it waits with us.
    // The peer lacks that waiting entry; it is still up to date.
    let journal = busy_forum(4, 40);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let newest = all.last().unwrap();
    let parent = newest.envelope.parents[0];
    let ours: Vec<_> = all.iter().filter(|e| e.id != parent).cloned().collect();
    let theirs: Vec<_> = all.iter().filter(|e| e.id != newest.id).cloned().collect();
    let mut us = peer(&journal, &ours, &EVERYONE, &dir.path().join("a"));
    let mut them = peer(&journal, &theirs, &EVERYONE, &dir.path().join("b"));
    assert!(us.store.waiting().iter().any(|e| e.id == newest.id));
    let session = run_opener(&mut us, &mut them, |_, _| {}).unwrap();
    assert_eq!(session.peer_was_current(), Some(true));
}
