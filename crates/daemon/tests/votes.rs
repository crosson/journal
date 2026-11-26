// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Admin proposals inside the journal, as the app uses them (SPEC §6.9).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::PostRights;
use journal_daemon::quorum::{AdminChange, Proposal};
use journal_daemon::read;
use journal_daemon::votes::{self, Approved};
use journal_daemon::write::Writer;
use journal_store::JournalStore;

/// These admins founded it; Erin joined with no probation.
fn store_with(admins: &[Person], dir: &Path) -> (Journal, JournalStore) {
    let ids: Vec<Id> = admins.iter().map(|p| p.id()).collect();
    let mut knobs = knobs();
    knobs.probation_posts = 0;
    let mut journal = Journal::with_admins(&ids, knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    journal.add(ERIN, &admit_with(journal.id(), invite, 1, ERIN), &[invite]);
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
    (journal, store)
}

/// Write as `who`, from a device no builder entry used.
fn act<T>(
    store: &mut JournalStore,
    journal: &Journal,
    who: Person,
    work: impl FnOnce(&mut Writer<'_>) -> T,
) -> T {
    let key = who.device(DEVICES - 1);
    let mut writer = Writer {
        store,
        identities: &journal.identities,
        author: who.id(),
        device: &key,
    };
    work(&mut writer)
}

fn make_erin_admin(journal: &Journal) -> journal_core::journal::JournalFacts {
    Proposal::new(journal.id(), AdminChange::Add(ERIN.id()))
        .unwrap()
        .facts(Vec::new())
}

fn erin_is_admin(store: &JournalStore) -> bool {
    read::person(store, &ERIN.id()).role == Some("admin")
}

#[test]
fn with_two_admins_one_approve_does_it() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut store) = store_with(&[ALICE, BOB], dir.path());
    let action = make_erin_admin(&journal);
    let proposal = act(&mut store, &journal, ALICE, |w| votes::propose(w, &action)).unwrap();
    let open = votes::open_proposals(&store);
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].agreed.as_slice(), open[0].majority),
        (&[ALICE.id()][..], 2)
    );
    assert!(!erin_is_admin(&store), "a proposal changes nothing");

    let did = act(&mut store, &journal, BOB, |w| votes::approve(w, &proposal)).unwrap();
    assert!(matches!(did, Approved::Done(_)));
    assert!(erin_is_admin(&store));
    assert!(
        votes::open_proposals(&store).is_empty(),
        "done, so no longer open"
    );
}

#[test]
fn with_four_admins_it_takes_three() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut store) = store_with(&[ALICE, BOB, CAROL, DAVE], dir.path());
    let action = make_erin_admin(&journal);
    let proposal = act(&mut store, &journal, ALICE, |w| votes::propose(w, &action)).unwrap();
    let first = act(&mut store, &journal, BOB, |w| votes::approve(w, &proposal)).unwrap();
    assert!(matches!(first, Approved::Added(_)));
    assert_eq!(votes::open_proposals(&store)[0].agreed.len(), 2);
    assert!(!erin_is_admin(&store));
    let second = act(&mut store, &journal, CAROL, |w| {
        votes::approve(w, &proposal)
    })
    .unwrap();
    assert!(matches!(second, Approved::Done(_)));
    assert!(erin_is_admin(&store));
}

#[test]
fn a_cancelled_proposal_closes() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut store) = store_with(&[ALICE, BOB], dir.path());
    let action = make_erin_admin(&journal);
    let proposal = act(&mut store, &journal, ALICE, |w| votes::propose(w, &action)).unwrap();
    act(&mut store, &journal, ALICE, |w| votes::cancel(w, &proposal)).unwrap();
    assert!(votes::open_proposals(&store).is_empty());
    let late = act(&mut store, &journal, BOB, |w| votes::approve(w, &proposal));
    assert!(late.is_err());
    assert!(!erin_is_admin(&store));
}

#[test]
fn archiving_goes_through_a_proposal_too() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut store) = store_with(&[ALICE, BOB], dir.path());
    let action = journal_daemon::archive::archive_facts(&store, None).unwrap();
    let proposal = act(&mut store, &journal, ALICE, |w| votes::propose(w, &action)).unwrap();
    assert!(read::archived(&store).is_none());
    let did = act(&mut store, &journal, BOB, |w| votes::approve(w, &proposal)).unwrap();
    assert!(matches!(did, Approved::Done(_)));
    assert!(read::archived(&store).is_some());
}
