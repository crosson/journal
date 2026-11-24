// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::journal::{
    JournalState, PostRights, SnapshotMember, SnapshotPart, SnapshotPin, build_journal,
};
use journal_core::{Id, JournalError};

/// RC Vol. 1. Alice and Bob are admins. Carol joined and posted (approved),
/// Bob replied, and Carol edited her post twice. Carol invited Dave, who is
/// on probation. Returns the journal and its key entries.
struct Vol1 {
    journal: Journal,
    topic: Id,
    post: Id,
    reply: Id,
    edits: [Id; 2],
    last: Id,
}

fn vol1() -> Vol1 {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 5), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let approved = journal.add(ALICE, &approve(post), &[post]);
    let reply = journal.add(BOB, &comment(post), &[approved]);
    let first = journal.add_with_words(CAROL, &edit(post), &[reply], "first fix");
    let second = journal.add_with_words(CAROL, &edit(post), &[first], "second fix");
    Vol1 {
        journal,
        topic,
        post,
        reply,
        edits: [first, second],
        last: second,
    }
}

fn member(who: Person, invited_by: Option<Person>, needs: Option<u16>) -> SnapshotMember {
    SnapshotMember {
        identity: who.id(),
        invited_by: invited_by.map(|p| p.id()),
        needs,
    }
}

/// The snapshot Alice writes for Vol. 2: Erin is a mod, Carol and Dave
/// come along (Dave still needs 3 posts), the post is pinned, and the
/// topic, post, reply, and edits are carried, oldest first.
fn snapshot(v: &Vol1) -> SnapshotPart {
    SnapshotPart {
        part: 0,
        of: 0,
        mods: vec![ERIN.id()],
        members: vec![
            member(CAROL, Some(ALICE), None),
            member(DAVE, Some(CAROL), Some(3)),
            member(ERIN, Some(ALICE), None),
        ],
        pinned: vec![SnapshotPin {
            post: v.post,
            position: 1,
        }],
        carried: vec![v.topic, v.post, v.reply, v.edits[0], v.edits[1]],
    }
}

fn vol2(v: &Vol1) -> Journal {
    let admins = [ALICE.id(), BOB.id()];
    v.journal
        .successor(ALICE, &admins, &[v.last], vec![snapshot(v)])
}

fn build_error(journal: &Journal) -> JournalError {
    build_journal(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .unwrap_err()
}

fn graduated(state: &JournalState, who: Person) -> bool {
    state.current().member(&who.id()).unwrap().graduated
}

#[test]
fn a_successor_starts_from_its_snapshot() {
    let v = vol1();
    let next = vol2(&v);
    let state = assert_same_in_any_order(&next);
    let now = state.current();
    for person in [ALICE, BOB, CAROL, DAVE, ERIN] {
        assert!(now.is_member(&person.id()), "member {}", person.0);
    }
    let mut admins = vec![ALICE.id(), BOB.id()];
    admins.sort();
    assert_eq!(now.admins, admins);
    assert_eq!(now.mods, vec![ERIN.id()]);
    assert!(now.topic(&v.topic).is_some());
    for id in [v.post, v.reply, v.edits[0], v.edits[1]] {
        assert!(state.accepted.contains_key(&id), "carried {id:?}");
    }
    assert!(state.is_before(&v.edits[0], &v.edits[1]), "order kept");
    assert_eq!(state.pin_position(&v.post, &state.everything()), Some(1));
    assert_eq!(state.pinned_in(&v.topic, &state.everything()), vec![v.post]);
    assert!(!graduated(&state, DAVE));
    assert!(graduated(&state, CAROL));
}

#[test]
fn new_entries_come_after_the_snapshot() {
    let v = vol1();
    let mut next = vol2(&v);
    let genesis = next.id();
    let early = next.add(BOB, &comment(v.post), &[genesis]);
    let end = next.snapshot_end();
    let fine = next.add(BOB, &comment(v.post), &[end]);
    let state = assert_same_in_any_order(&next);
    assert_eq!(
        rejected_error(&state, early),
        Some(JournalError::SnapshotNotSeen)
    );
    assert!(state.accepted.contains_key(&fine));
}

#[test]
fn carried_posts_work_like_the_successors_own() {
    let v = vol1();
    let mut next = vol2(&v);
    let end = next.snapshot_end();
    let reply = next.add(DAVE, &comment(v.post), &[end]);
    let star = next.add(BOB, &star(v.post, true), &[end]);
    let by_bob = next.add(BOB, &delete(v.post), &[end]);
    let by_carol = next.add(CAROL, &edit(v.post), &[end]);
    let state = assert_same_in_any_order(&next);
    assert!(state.accepted.contains_key(&reply));
    assert!(state.accepted.contains_key(&star));
    assert!(rejected_error(&state, by_bob).is_some());
    assert!(state.accepted.contains_key(&by_carol));
}

#[test]
fn probation_counts_from_the_snapshot() {
    let v = vol1();
    let mut next = vol2(&v);
    let mut last = next.snapshot_end();
    for n in 0..3 {
        let post = next.add(DAVE, &new_post(v.topic), &[last]);
        last = next.add(ALICE, &approve(post), &[post]);
        let state = next.build();
        assert_eq!(graduated(&state, DAVE), n == 2, "after {} posts", n + 1);
    }
    assert_same_in_any_order(&next);
}

#[test]
fn snapshot_mods_pins_and_invites_can_change_later() {
    let v = vol1();
    let mut next = vol2(&v);
    let end = next.snapshot_end();
    let unpin = next.add(ERIN, &pin(v.post, None), &[end]);
    let revoke = next.add(ALICE, &revoke_member(CAROL, true), &[unpin]);
    next.add(ALICE, &remove_mod(ERIN), &[revoke]);
    let state = assert_same_in_any_order(&next);
    let now = state.current();
    assert_eq!(state.pin_position(&v.post, &state.everything()), None);
    assert!(!now.is_member(&CAROL.id()));
    assert!(
        !now.is_member(&DAVE.id()),
        "Carol invited Dave: same branch"
    );
    assert!(now.mods.is_empty());
}

#[test]
fn only_listed_entries_come_along() {
    let v = vol1();
    let mut next = vol2(&v);
    // A peer hands over an old entry the snapshot didn't list.
    let unlisted = v
        .journal
        .entries
        .iter()
        .find(|e| e.envelope.entry_type == "member.admit")
        .unwrap()
        .clone();
    let id = unlisted.id;
    next.entries.push(unlisted);
    let state = assert_same_in_any_order(&next);
    assert!(!state.accepted.contains_key(&id));
    assert_eq!(rejected_error(&state, id), Some(JournalError::WrongLog));
}

#[test]
fn a_carried_entry_waits_for_its_authors_identity() {
    let v = vol1();
    let mut next = vol2(&v);
    let bob = next.identities.remove(&BOB.id()).unwrap();
    let state = next.build();
    assert!(!state.accepted.contains_key(&v.reply));
    assert_eq!(
        rejected_error(&state, v.reply),
        None,
        "waiting, not refused"
    );
    assert!(state.accepted.contains_key(&v.post));
    next.identities.insert(BOB.id(), bob);
    assert!(next.build().accepted.contains_key(&v.reply));
}

#[test]
fn a_snapshot_must_be_whole() {
    let v = vol1();
    let mut first = snapshot(&v);
    first.part = 1;
    first.of = 2;
    let admins = [ALICE.id(), BOB.id()];
    let half = v
        .journal
        .successor_with(ALICE, &admins, &[v.last], vec![first.clone()]);
    assert_eq!(build_error(&half), JournalError::SnapshotMissing);

    let mut wrong = first;
    wrong.part = 2;
    let misnumbered = v
        .journal
        .successor_with(ALICE, &admins, &[v.last], vec![wrong]);
    assert_eq!(build_error(&misnumbered), JournalError::BadSnapshot);
}

#[test]
fn a_snapshot_can_come_in_parts() {
    let v = vol1();
    let mut first = snapshot(&v);
    let mut second = snapshot(&v);
    first.carried = vec![v.topic, v.post];
    first.pinned.clear();
    second.carried = vec![v.reply, v.edits[0], v.edits[1]];
    second.members.clear();
    second.mods.clear();
    let admins = [ALICE.id(), BOB.id()];
    let next = v
        .journal
        .successor(ALICE, &admins, &[v.last], vec![first, second]);
    let state = assert_same_in_any_order(&next);
    assert!(state.accepted.contains_key(&v.edits[1]));
    assert!(state.current().is_member(&DAVE.id()));
    assert_eq!(state.pin_position(&v.post, &state.everything()), Some(1));
}

#[test]
fn a_snapshot_anywhere_else_is_out_of_place() {
    let v = vol1();
    let mut next = vol2(&v);
    let end = next.snapshot_end();
    let mut late = snapshot(&v);
    late.part = 1;
    late.of = 1;
    let stray = next.add(
        ALICE,
        &journal_core::journal::JournalFacts::Snapshot(late),
        &[end],
    );
    let state = assert_same_in_any_order(&next);
    assert_eq!(
        rejected_error(&state, stray),
        Some(JournalError::SnapshotOutOfPlace)
    );
}

#[test]
fn a_successor_can_be_forked() {
    let v = vol1();
    let mut next = vol2(&v);
    let end = next.snapshot_end();
    let reply = next.add(DAVE, &comment(v.post), &[end]);
    let fork = next.fork(BOB, &[BOB.id()], knobs(), &[reply]);
    let state = assert_same_in_any_order(&fork);
    assert!(
        state.accepted.contains_key(&v.post),
        "carried, then inherited"
    );
    assert!(state.accepted.contains_key(&reply));
    assert!(state.current().is_member(&DAVE.id()));
}

#[test]
fn only_posts_comments_edits_topics_and_moves_are_carried() {
    let v = vol1();
    let admit = v
        .journal
        .entries
        .iter()
        .find(|e| e.envelope.entry_type == "member.admit")
        .unwrap()
        .id;
    let mut part = snapshot(&v);
    part.carried.push(admit);
    let admins = [ALICE.id(), BOB.id()];
    let next = v.journal.successor(ALICE, &admins, &[v.last], vec![part]);
    let state = assert_same_in_any_order(&next);
    assert!(!state.accepted.contains_key(&admit));
    assert!(state.accepted.contains_key(&v.post));
}

#[test]
fn a_successor_cannot_carry_its_own_entries() {
    let v = vol1();
    let mut first = snapshot(&v);
    first.carried.clear();
    let mut second = snapshot(&v);
    let admins = [ALICE.id(), BOB.id()];
    // Build once to learn the first part's ID, then list it as carried.
    let probe = v.journal.successor(
        ALICE,
        &admins,
        &[v.last],
        vec![first.clone(), second.clone()],
    );
    let first_part = probe.entries[1].id;
    second.carried.insert(0, first_part);
    let next = v
        .journal
        .successor(ALICE, &admins, &[v.last], vec![first, second]);
    assert_eq!(next.entries[1].id, first_part);
    let state = assert_same_in_any_order(&next);
    assert!(state.accepted.contains_key(&v.post));
    assert!(!state.inherited.contains(&first_part));
}

#[test]
fn carried_entries_may_arrive_after_the_rest() {
    let v = vol1();
    let next = vol2(&v);
    let own: Vec<_> = next
        .entries
        .iter()
        .filter(|e| e.envelope.log == Some(next.id()) || e.id == next.id())
        .cloned()
        .collect();
    let carried: Vec<_> = next
        .entries
        .iter()
        .filter(|e| e.envelope.log != Some(next.id()) && e.id != next.id())
        .cloned()
        .collect();
    let mut checker = journal_core::journal::JournalChecker::new(
        &next.id(),
        &own,
        &next.bodies,
        &next.identities,
    )
    .unwrap();
    checker
        .add(&carried, &[], &next.bodies, &next.identities)
        .unwrap();
    common::same::assert_same_meaning(checker.state(), &next.build(), "late carried");
}

#[test]
fn a_carried_move_keeps_the_post_where_it_was_moved() {
    let mut v = vol1();
    let other = v
        .journal
        .add(ALICE, &new_topic(PostRights::Members), &[v.last]);
    let moved = v.journal.add(ALICE, &move_post(v.post, other), &[other]);
    let mut part = snapshot(&v);
    part.carried.extend([other, moved]);
    let admins = [ALICE.id(), BOB.id()];
    let next = v.journal.successor(ALICE, &admins, &[moved], vec![part]);
    let state = assert_same_in_any_order(&next);
    assert!(state.accepted.contains_key(&moved));
    assert_eq!(state.post_topic(&v.post, &state.everything()), Some(other));
}
