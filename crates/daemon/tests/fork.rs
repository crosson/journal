// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The fork wizard's choices (SPEC §7.1, §7.4).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{PostRights, Role, Visibility};
use journal_daemon::fork::{ForkPlan, fork};
use journal_daemon::me::MyIdentity;
use journal_daemon::{DaemonError, Home};
use journal_store::JournalStore;

/// Alice and Bob are admins; Carol and Dave join, and Dave is a mod.
fn parent(dir: &std::path::Path) -> (Journal, JournalStore) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    journal.add(ALICE, &grant_mod(DAVE), &[dave]);
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let none = BTreeSet::new();
    let mut store = JournalStore::create(
        &dir.join("parent"),
        genesis,
        body,
        &journal.identities,
        &none,
    )
    .unwrap();
    let rest = &journal.entries[1..];
    let bodies: Vec<Vec<u8>> = rest
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|h| journal.bodies[&h].clone())
        .collect();
    store.add_batch(rest, &bodies, &journal.identities).unwrap();
    (journal, store)
}

fn alice() -> MyIdentity {
    MyIdentity {
        branch: 0,
        id: ALICE.id(),
        device: ALICE.device(0),
    }
}

fn home(dir: &std::path::Path) -> Home {
    let home = Home::at(dir.join("home"));
    home.make_folders().unwrap();
    home
}

fn plan(co_admins: Vec<Id>, keep_mods: bool) -> ForkPlan {
    ForkPlan {
        name: "Club 2".to_string(),
        private: false,
        co_admins,
        keep_mods,
    }
}

fn role_of(store: &JournalStore, who: Id) -> Option<Role> {
    let members = store.viewer().members();
    members.into_iter().find(|m| m.identity == who)?.role
}

#[test]
fn a_fork_has_fresh_admins_and_no_mods_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, parent) = parent(dir.path());
    let home = home(dir.path());
    let made = fork(
        &home,
        &parent,
        alice(),
        journal.identities.clone(),
        &plan(vec![CAROL.id()], false),
    )
    .unwrap();
    let store = &made.store;
    assert_eq!(role_of(store, ALICE.id()), Some(Role::Admin));
    assert_eq!(
        role_of(store, CAROL.id()),
        Some(Role::Admin),
        "picked as co-admin"
    );
    assert_eq!(
        role_of(store, BOB.id()),
        None,
        "the parent's admins don't come along"
    );
    assert_eq!(
        role_of(store, DAVE.id()),
        None,
        "nor its mods, unless asked"
    );
}

#[test]
fn keeping_mods_grants_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, parent) = parent(dir.path());
    let home = home(dir.path());
    let made = fork(
        &home,
        &parent,
        alice(),
        journal.identities.clone(),
        &plan(Vec::new(), true),
    )
    .unwrap();
    assert_eq!(role_of(&made.store, DAVE.id()), Some(Role::Mod));
}

#[test]
fn a_co_admin_must_be_a_member() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, parent) = parent(dir.path());
    let home = home(dir.path());
    let result = fork(
        &home,
        &parent,
        alice(),
        journal.identities.clone(),
        &plan(vec![MALLORY.id()], false),
    );
    assert!(matches!(result, Err(DaemonError::NotAMember)));
}

#[test]
fn a_private_fork_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, parent) = parent(dir.path());
    let home = home(dir.path());
    let mut choices = plan(Vec::new(), false);
    choices.private = true;
    let made = fork(
        &home,
        &parent,
        alice(),
        journal.identities.clone(),
        &choices,
    )
    .unwrap();
    let knobs = made.store.state().genesis_knobs;
    assert_eq!(knobs.visibility, Visibility::Private);
}
