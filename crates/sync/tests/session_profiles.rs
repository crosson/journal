// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Known identity logs stay fresh, and display names travel with them
//! (SPEC §14.4).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use common::journal::*;
use journal_core::identity::DeviceKind;
use journal_core::journal::PostRights;
use journal_sync::session::{Local, Misbehavior, SessionError};
use journal_sync::wire::Message;
use peers::*;

/// A small journal Alice founded, held by two peers. `named` holds a
/// newer log for Alice, with a profile naming her "Alice".
fn two_peers(dir: &std::path::Path) -> (Local, Local) {
    let mut journal = Journal::without_probation();
    journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let entries = &journal.entries[1..];
    let mut named = peer(&journal, entries, &[ALICE], &dir.join("named"));
    let (log, bodies) = ALICE.log_with_profiles(&["Alice"]);
    named.identity_store.add_many(&log).unwrap();
    named
        .identity_store
        .add_profile(&ALICE.id(), &bodies[0])
        .unwrap();
    named.identities = named.identity_store.load_all().unwrap();
    let plain = peer(&journal, entries, &[ALICE], &dir.join("plain"));
    (named, plain)
}

fn name_of(local: &Local) -> Option<String> {
    local
        .identity_store
        .profile(&ALICE.id())
        .unwrap()?
        .display_name
}

#[test]
fn a_new_name_reaches_a_peer_that_had_the_old_log() {
    let dir = tempfile::tempdir().unwrap();
    let (mut named, mut plain) = two_peers(dir.path());
    assert_eq!(name_of(&plain), None);
    let before = plain.store.change_count();
    run(&mut plain, &mut named, |_, _| {}).unwrap();
    assert_eq!(name_of(&plain), Some("Alice".to_string()));
    let head = |local: &Local| local.identities[&ALICE.id()].head;
    assert_eq!(head(&plain), head(&named), "the log caught up too");
    assert!(plain.store.change_count() > before, "the app hears of it");
}

#[test]
fn it_flows_the_other_way_too() {
    let dir = tempfile::tempdir().unwrap();
    let (mut named, mut plain) = two_peers(dir.path());
    run(&mut named, &mut plain, |_, _| {}).unwrap();
    assert_eq!(name_of(&plain), Some("Alice".to_string()));
}

#[test]
fn peers_that_agree_ask_for_no_logs() {
    let dir = tempfile::tempdir().unwrap();
    let (mut named, mut plain) = two_peers(dir.path());
    run(&mut plain, &mut named, |_, _| {}).unwrap();
    let mut asked = 0;
    run(&mut plain, &mut named, |_, message| {
        if let Message::WantLog { identities } = message
            && identities.contains(&ALICE.id())
        {
            asked += 1;
        }
    })
    .unwrap();
    assert_eq!(asked, 0);
}

#[test]
fn a_profile_body_from_nowhere_is_misbehavior() {
    let dir = tempfile::tempdir().unwrap();
    let (mut named, mut plain) = two_peers(dir.path());
    let result = run(&mut plain, &mut named, |to, message| {
        if let (To::Opener, Message::Log { profile, .. }) = (to, message) {
            *profile = Some(b"someone else's words".to_vec());
        }
    });
    let Err((To::Opener, SessionError::Misbehaved(what))) = result else {
        panic!("expected misbehavior, got {result:?}");
    };
    assert_eq!(what, Misbehavior::NotInLog);
    assert_eq!(name_of(&plain), None);
}

#[test]
fn a_log_that_grew_reaches_a_peer_that_had_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::without_probation();
    journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let entries = &journal.entries[1..];
    let mut grown = peer(&journal, entries, &[ALICE], &dir.path().join("grown"));
    let cert = ALICE.cert(DeviceKind::App, &ALL_ACTIONS);
    grown
        .identity_store
        .add_many(&ALICE.log_plus(&[cert]))
        .unwrap();
    grown.identities = grown.identity_store.load_all().unwrap();
    let mut old = peer(&journal, entries, &[ALICE], &dir.path().join("old"));
    let head = |local: &Local| local.identities[&ALICE.id()].head;
    assert_ne!(head(&old), head(&grown));
    run(&mut old, &mut grown, |_, _| {}).unwrap();
    assert_eq!(head(&old), head(&grown), "the new cert came");
}
