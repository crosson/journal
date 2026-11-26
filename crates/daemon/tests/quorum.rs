// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Admin changes with approvals passed by copy and paste (SPEC §6.9).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::journal::*;
use journal_core::journal::{PostRights, ReasonCode};
use journal_core::{Id, SecretKey};
use journal_daemon::quorum::{
    AdminChange, Proposal, approvals_needed, approve, finish, read_approval,
};
use journal_daemon::write::Writer;
use journal_daemon::{DaemonError, read};
use journal_store::JournalStore;

/// These admins founded it; Carol joined with no probation.
fn forum(admins: &[Person]) -> Journal {
    let ids: Vec<Id> = admins.iter().map(|p| p.id()).collect();
    let mut knobs = knobs();
    knobs.probation_posts = 0;
    let mut journal = Journal::with_admins(&ids, knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    journal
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

fn writer<'a>(store: &'a mut JournalStore, journal: &'a Journal, key: &'a SecretKey) -> Writer<'a> {
    Writer {
        store,
        identities: &journal.identities,
        author: ALICE.id(),
        device: key,
    }
}

fn is_admin(store: &JournalStore, who: Person) -> bool {
    read::person(store, &who.id()).role == Some("admin")
}

#[test]
fn a_proposal_block_reads_back_the_same() {
    let journal = forum(&[ALICE]);
    let remove = AdminChange::Remove {
        target: BOB.id(),
        reason: ReasonCode::Rules,
    };
    for change in [AdminChange::Add(CAROL.id()), remove] {
        let proposal = Proposal::new(journal.id(), change).unwrap();
        let text = proposal.to_block().unwrap();
        assert!(text.starts_with("jrnl-propose:"));
        // Chat apps break long lines.
        let pasted = format!("  {}\n{}  ", &text[..40], &text[40..]);
        assert_eq!(Proposal::from_block(&pasted).unwrap(), proposal);
    }
}

#[test]
fn junk_and_huge_blocks_are_refused() {
    for text in [
        "hello",
        "jrnl-propose:zz",
        "jrnl-propose:a0",
        &"a".repeat(5000),
    ] {
        assert!(matches!(
            Proposal::from_block(text),
            Err(DaemonError::BadBlock)
        ));
    }
}

#[test]
fn one_admin_acts_alone() {
    let journal = forum(&[ALICE]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&journal, dir.path());
    assert_eq!(approvals_needed(&store), 0);
    let proposal = Proposal::new(journal.id(), AdminChange::Add(CAROL.id())).unwrap();
    let key = ALICE.device(DEVICES - 1);
    finish(
        &mut writer(&mut store, &journal, &key),
        &proposal,
        Vec::new(),
    )
    .unwrap();
    assert!(is_admin(&store, CAROL));
}

#[test]
fn with_two_admins_the_other_must_approve() {
    let journal = forum(&[ALICE, BOB]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&journal, dir.path());
    assert_eq!(approvals_needed(&store), 1);
    let proposal = Proposal::new(journal.id(), AdminChange::Add(CAROL.id())).unwrap();
    let text = Proposal::from_block(&proposal.to_block().unwrap()).unwrap();
    let key = ALICE.device(DEVICES - 1);

    let alone = finish(
        &mut writer(&mut store, &journal, &key),
        &proposal,
        Vec::new(),
    );
    assert!(alone.is_err(), "Bob hasn't approved");
    assert!(!is_admin(&store, CAROL));

    let bob = BOB.device(DEVICES - 1);
    let block = approve(&text, BOB.id(), &bob).unwrap();
    let approval = read_approval(&proposal, &block).unwrap();
    finish(
        &mut writer(&mut store, &journal, &key),
        &proposal,
        vec![approval],
    )
    .unwrap();
    assert!(is_admin(&store, CAROL));
}

#[test]
fn an_approval_fits_only_its_own_proposal() {
    let journal = forum(&[ALICE, BOB]);
    let first = Proposal::new(journal.id(), AdminChange::Add(CAROL.id())).unwrap();
    let second = Proposal::new(journal.id(), AdminChange::Add(CAROL.id())).unwrap();
    let block = approve(&first, BOB.id(), &BOB.device(DEVICES - 1)).unwrap();
    assert!(read_approval(&first, &block).is_ok());
    assert!(matches!(
        read_approval(&second, &block),
        Err(DaemonError::NotThisProposal)
    ));
}

#[test]
fn a_changed_approval_is_refused() {
    let journal = forum(&[ALICE, BOB]);
    let proposal = Proposal::new(journal.id(), AdminChange::Add(CAROL.id())).unwrap();
    let block = approve(&proposal, BOB.id(), &BOB.device(DEVICES - 1)).unwrap();
    // Flip one hex digit near the end, inside the signature.
    let at = block.len() - 3;
    let flipped = if &block[at..=at] == "0" { "1" } else { "0" };
    let changed = format!("{}{}{}", &block[..at], flipped, &block[at + 1..]);
    assert!(matches!(
        read_approval(&proposal, &changed),
        Err(DaemonError::BadBlock)
    ));
}

#[test]
fn removing_an_admin_takes_the_others_too() {
    let journal = forum(&[ALICE, BOB, CAROL]);
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_of(&journal, dir.path());
    assert_eq!(approvals_needed(&store), 1, "2 of 3, Alice is one");
    let change = AdminChange::Remove {
        target: BOB.id(),
        reason: ReasonCode::Other,
    };
    let proposal = Proposal::new(journal.id(), change).unwrap();
    let carol = approve(&proposal, CAROL.id(), &CAROL.device(DEVICES - 1)).unwrap();
    let approval = read_approval(&proposal, &carol).unwrap();
    let key = ALICE.device(DEVICES - 1);
    finish(
        &mut writer(&mut store, &journal, &key),
        &proposal,
        vec![approval],
    )
    .unwrap();
    assert!(!is_admin(&store, BOB));
}

#[test]
fn a_change_proposed_in_the_journal_has_the_same_block() {
    let journal = forum(&[ALICE, BOB]);
    let remove = AdminChange::Remove {
        target: BOB.id(),
        reason: ReasonCode::Spam,
    };
    for change in [AdminChange::Add(CAROL.id()), remove] {
        let proposal = Proposal::new(journal.id(), change).unwrap();
        let facts = proposal.facts(Vec::new());
        assert_eq!(Proposal::from_facts(journal.id(), &facts), Some(proposal));
    }
}
