// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Leaving a journal (SPEC §6): a signed leave that everyone hears about.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::journal::*;
use journal_core::journal::{JournalFacts, PostRights, Status};
use journal_daemon::leave::{last_admin, leave_facts};
use journal_daemon::write::{Writer, write_as};
use journal_store::JournalStore;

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

#[test]
fn a_member_can_leave_and_take_their_words() {
    let mut knobs = knobs();
    knobs.probation_posts = 0;
    let mut journal = Journal::with_admins(&[ALICE.id()], knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let admit = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add(CAROL, &new_post(topic), &[admit]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&journal, dir.path());
    assert!(last_admin(&store, &ALICE.id()));
    assert!(!last_admin(&store, &CAROL.id()));

    let facts = leave_facts(&store, &CAROL.id(), true);
    let JournalFacts::MemberLeave { cut, .. } = &facts else {
        panic!("not a leave");
    };
    assert_eq!(cut.len(), 2, "her two devices here: the admit and the post");

    let key = CAROL.device(DEVICES - 1);
    let mut writer = Writer {
        store: &mut store,
        identities: &journal.identities,
        author: CAROL.id(),
        device: &key,
    };
    write_as(&mut writer, &facts, None).unwrap();
    assert!(
        !store.state().current().is_member(&CAROL.id()),
        "she is gone"
    );
    assert_eq!(
        store.viewer().status(&post),
        Status::Deleted,
        "and her words"
    );
}
