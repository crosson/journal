// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Mods, stepping down, and removing members, signed through a writer as
//! the app does.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{PostRights, ReasonCode, Role, Status, Sweep};
use journal_daemon::write::Writer;
use journal_daemon::{read, roles};
use journal_store::JournalStore;

/// Alice is the one admin; Carol joined with no probation and posted.
struct Forum {
    journal: Journal,
    post: Id,
}

fn forum() -> Forum {
    let mut knobs = knobs();
    knobs.probation_posts = 0;
    let mut journal = Journal::with_admins(&[ALICE.id()], knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add_with_words(CAROL, &new_post(topic), &[carol], "buy pills");
    Forum { journal, post }
}

fn store_of(journal: &Journal, dir: &Path) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let mut store = JournalStore::create(
        &dir.join("journal"),
        genesis,
        body,
        &journal.identities,
        &BTreeSet::new(),
    )
    .unwrap();
    let entries = &journal.entries[1..];
    let bodies: Vec<Vec<u8>> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect();
    store
        .add_batch(entries, &bodies, &journal.identities)
        .unwrap();
    store
}

/// Sign as `who` with a device no builder entry used, so its chain is new.
fn as_person<'a>(
    store: &'a mut JournalStore,
    journal: &'a Journal,
    who: Person,
    key: &'a journal_core::SecretKey,
) -> Writer<'a> {
    Writer {
        store,
        identities: &journal.identities,
        author: who.id(),
        device: key,
    }
}

fn role_of(store: &JournalStore, who: Person) -> Option<&'static str> {
    read::person(store, &who.id()).role
}

#[test]
fn an_admin_makes_and_removes_a_mod() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&forum.journal, dir.path());
    let alice = ALICE.device(DEVICES - 1);
    roles::grant_mod(
        &mut as_person(&mut store, &forum.journal, ALICE, &alice),
        &CAROL.id(),
    )
    .unwrap();
    assert_eq!(role_of(&store, CAROL), Some("mod"));
    let mut writer = as_person(&mut store, &forum.journal, ALICE, &alice);
    roles::remove_mod(&mut writer, &CAROL.id(), ReasonCode::Other).unwrap();
    assert_eq!(role_of(&store, CAROL), None);
}

#[test]
fn a_mod_steps_down_alone() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&forum.journal, dir.path());
    let alice = ALICE.device(DEVICES - 1);
    roles::grant_mod(
        &mut as_person(&mut store, &forum.journal, ALICE, &alice),
        &CAROL.id(),
    )
    .unwrap();
    let carol = CAROL.device(DEVICES - 1);
    roles::step_down(
        &mut as_person(&mut store, &forum.journal, CAROL, &carol),
        Role::Mod,
    )
    .unwrap();
    assert_eq!(role_of(&store, CAROL), None);
    assert!(read::person(&store, &CAROL.id()).member, "still a member");
}

#[test]
fn a_member_who_is_not_a_mod_cannot_remove_anyone() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&forum.journal, dir.path());
    let carol = CAROL.device(DEVICES - 1);
    let mut writer = as_person(&mut store, &forum.journal, CAROL, &carol);
    let result = roles::revoke_member(
        &mut writer,
        &ALICE.id(),
        ReasonCode::Other,
        Sweep::None,
        false,
    );
    assert!(result.is_err());
    assert!(read::person(&store, &ALICE.id()).member);
}

#[test]
fn removing_with_a_sweep_hides_what_they_wrote() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&forum.journal, dir.path());
    let alice = ALICE.device(DEVICES - 1);
    let mut writer = as_person(&mut store, &forum.journal, ALICE, &alice);
    roles::revoke_member(
        &mut writer,
        &CAROL.id(),
        ReasonCode::Spam,
        Sweep::Hide,
        false,
    )
    .unwrap();
    assert!(!read::person(&store, &CAROL.id()).member);
    assert_eq!(store.viewer().status(&forum.post), Status::Hidden);
}
