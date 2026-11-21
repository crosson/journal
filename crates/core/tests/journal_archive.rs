// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::journal::{JournalState, PostRights, view_journal};
use journal_core::{Id, JournalError};

/// Alice, Bob, and Carol are admins. Dave joined and posted. Returns the
/// journal, the topic, and Dave's post: the final head in most tests.
fn club() -> (Journal, Id, Id) {
    let admins = [ALICE.id(), BOB.id(), CAROL.id()];
    let mut k = knobs();
    k.probation_posts = 0;
    let mut journal = Journal::with_admins(&admins, k);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[invite]);
    let post = journal.add(DAVE, &new_post(topic), &[dave]);
    (journal, topic, post)
}

fn void(state: &JournalState, id: Id) -> bool {
    state.links.contains_key(&id)
}

#[test]
fn an_archive_freezes_the_journal_at_its_final_heads() {
    let (mut journal, topic, head) = club();
    // Posted after the line the admins signed, before the archive came out.
    let late = journal.add(DAVE, &new_post(topic), &[head]);
    let facts = approved(journal.id(), archive(&[head], 1), &[BOB]);
    let archived = journal.add(ALICE, &facts, &[late]);
    // Made without seeing the archive: void. Made after seeing it: refused.
    let unaware = journal.add(DAVE, &new_post(topic), &[head]);
    let aware = journal.add(DAVE, &new_post(topic), &[archived]);
    let delete = journal.add(DAVE, &delete(head), &[archived]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&archived));
    assert!(state.accepted.contains_key(&head));
    assert!(void(&state, late) && void(&state, unaware));
    assert_eq!(
        rejected_error(&state, aware),
        Some(JournalError::JournalArchived)
    );
    assert_eq!(
        rejected_error(&state, delete),
        Some(JournalError::JournalArchived)
    );
    let shown = view_journal(&state, &journal.entries, &journal.bodies).archived;
    assert_eq!(
        shown.map(|a| (a.entry, a.successor)),
        Some((archived, None))
    );
}

#[test]
fn an_archive_needs_a_quorum() {
    let (mut journal, topic, head) = club();
    let facts = approved(journal.id(), archive(&[head], 1), &[]);
    let alone = journal.add(ALICE, &facts, &[head]);
    let after = journal.add(DAVE, &new_post(topic), &[head]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, alone),
        Some(JournalError::NotEnoughApprovals)
    );
    assert!(state.accepted.contains_key(&after), "not frozen");
}

#[test]
fn only_an_admin_archives() {
    let (mut journal, _, head) = club();
    let facts = approved(journal.id(), archive(&[head], 1), &[ALICE, BOB]);
    let by_dave = journal.add(DAVE, &facts, &[head]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, by_dave),
        Some(JournalError::NotAdmin)
    );
}

#[test]
fn an_archive_must_have_seen_its_final_heads() {
    let (mut journal, topic, head) = club();
    let later = journal.add(DAVE, &new_post(topic), &[head]);
    let facts = approved(journal.id(), archive(&[later], 1), &[BOB]);
    let blind = journal.add(ALICE, &facts, &[head]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, blind),
        Some(JournalError::FinalHeadsNotSeen)
    );
}

#[test]
fn final_heads_must_name_something() {
    let (mut journal, _, head) = club();
    let facts = approved(journal.id(), archive(&[], 1), &[BOB]);
    let empty = journal.add(ALICE, &facts, &[head]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, empty),
        Some(JournalError::BadFinalHeads)
    );
}

#[test]
fn of_two_archives_at_once_one_stands() {
    let (mut journal, _, head) = club();
    let first = approved(journal.id(), archive(&[head], 1), &[BOB]);
    let second = approved(journal.id(), archive(&[head], 2), &[CAROL]);
    let by_alice = journal.add(ALICE, &first, &[head]);
    let by_bob = journal.add(BOB, &second, &[head]);
    let state = assert_same_in_any_order(&journal);
    let standing = [by_alice, by_bob]
        .iter()
        .filter(|id| state.accepted.contains_key(id))
        .count();
    assert_eq!(standing, 1);
    assert!(void(&state, by_alice) || void(&state, by_bob));
}

#[test]
fn an_archived_journal_can_be_forked() {
    let (mut journal, topic, head) = club();
    let facts = approved(journal.id(), archive(&[head], 1), &[BOB]);
    let archived = journal.add(ALICE, &facts, &[head]);
    let mut fork = journal.fork(ERIN, &[ERIN.id()], knobs(), &[archived]);
    let genesis = fork.id();
    let revived = fork.add(DAVE, &new_post(topic), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    assert!(state.accepted.contains_key(&archived), "inherited");
    assert!(state.accepted.contains_key(&revived), "the fork lives on");
    let shown = view_journal(&state, &fork.entries, &fork.bodies);
    assert!(shown.archived.is_none());
}
