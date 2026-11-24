// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::{PostRights, SnapshotPart, suggest_snapshot, view_journal};

/// RC Vol. 1, all at time TS. Carol posts three times: one is pinned,
/// moved, and edited; one is deleted; one has a hidden comment and a
/// shown one. Dave is still on probation. Erin is a mod.
struct Vol1 {
    journal: Journal,
    topics: [Id; 2],
    pinned: Id,
    moved: Id,
    edit: Id,
    deleted: Id,
    plain: Id,
    shown: Id,
    hidden: Id,
    last: Id,
}

fn vol1() -> Vol1 {
    let mut j = Journal::new();
    let first = j.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let second = j.add(ALICE, &new_topic(PostRights::Members), &[first]);
    let invite = j.add(ALICE, &new_invite(1, 5), &[second]);
    let carol = j.add(CAROL, &admit_with(j.id(), invite, 1, CAROL), &[invite]);
    let dave = j.add(DAVE, &admit_with(j.id(), invite, 1, DAVE), &[carol]);
    let erin = j.add(ERIN, &admit_with(j.id(), invite, 1, ERIN), &[dave]);
    let made_mod = j.add(ALICE, &grant_mod(ERIN), &[erin]);
    let post = |j: &mut Journal, after: Id| {
        let post = j.add(CAROL, &new_post(first), &[after]);
        (post, j.add(ALICE, &approve(post), &[post]))
    };
    let (pinned, at) = post(&mut j, made_mod);
    let (deleted, at) = post(&mut j, at);
    let (plain, at) = post(&mut j, at);
    let pin_it = j.add(ERIN, &pin(pinned, Some(1)), &[at]);
    let moved = j.add(ERIN, &move_post(pinned, second), &[pin_it]);
    let edit = j.add(CAROL, &edit(pinned), &[moved]);
    let gone = j.add(CAROL, &delete(deleted), &[edit]);
    let shown = j.add(BOB, &comment(plain), &[gone]);
    let hidden = j.add(BOB, &comment(plain), &[shown]);
    let last = j.add(ERIN, &hide(hidden, true), &[hidden]);
    Vol1 {
        journal: j,
        topics: [first, second],
        pinned,
        moved,
        edit,
        deleted,
        plain,
        shown,
        hidden,
        last,
    }
}

fn suggest(v: &Vol1, since: u64) -> Vec<SnapshotPart> {
    let state = v.journal.build();
    let view = view_journal(&state, &v.journal.entries, &v.journal.bodies);
    suggest_snapshot(&state, &view, &v.journal.entries, since)
}

fn carried(parts: &[SnapshotPart]) -> Vec<Id> {
    parts
        .iter()
        .flat_map(|p| p.carried.iter().copied())
        .collect()
}

#[test]
fn shown_posts_come_with_their_shown_comments_edits_and_moves() {
    let v = vol1();
    let list = carried(&suggest(&v, TS));
    for id in [v.pinned, v.moved, v.edit, v.plain, v.shown] {
        assert!(list.contains(&id), "carried {id:?}");
    }
    for id in [v.deleted, v.hidden] {
        assert!(!list.contains(&id), "left behind {id:?}");
    }
    assert!(v.topics.iter().all(|t| list.contains(t)));
}

#[test]
fn old_posts_stay_behind_unless_pinned() {
    let v = vol1();
    let list = carried(&suggest(&v, TS + 1));
    assert!(list.contains(&v.pinned) && list.contains(&v.moved));
    assert!(!list.contains(&v.plain) && !list.contains(&v.shown));
    assert!(v.topics.iter().all(|t| list.contains(t)), "topics always");
}

#[test]
fn the_suggestion_makes_a_working_successor() {
    let v = vol1();
    let parts = suggest(&v, TS);
    assert_eq!(parts.len(), 1);
    let part = &parts[0];
    assert_eq!(part.mods, vec![ERIN.id()]);
    let dave = part
        .members
        .iter()
        .find(|m| m.identity == DAVE.id())
        .unwrap();
    assert_eq!(dave.needs, Some(knobs().probation_posts));
    assert_eq!(dave.invited_by, Some(ALICE.id()));
    assert!(part.members.iter().all(|m| m.identity != ALICE.id()));

    let admins = [ALICE.id(), BOB.id()];
    let next = v.journal.successor(ALICE, &admins, &[v.last], parts);
    let state = assert_same_in_any_order(&next);
    let everything = state.everything();
    for id in carried(&suggest(&v, TS)) {
        assert!(state.accepted.contains_key(&id), "accepted {id:?}");
    }
    assert_eq!(state.post_topic(&v.pinned, &everything), Some(v.topics[1]));
    assert_eq!(state.pin_position(&v.pinned, &everything), Some(1));
    assert!(state.current().is_member(&DAVE.id()));
    let graduated = |s: &journal_core::journal::JournalState| {
        s.current().member(&CAROL.id()).unwrap().graduated
    };
    assert_eq!(graduated(&state), graduated(&v.journal.build()));
}

#[test]
fn carried_entries_come_oldest_first() {
    let v = vol1();
    let list = carried(&suggest(&v, TS));
    let at = |id: Id| list.iter().position(|x| *x == id).unwrap();
    assert!(at(v.topics[0]) < at(v.pinned), "topic before its post");
    assert!(at(v.pinned) < at(v.moved) && at(v.moved) < at(v.edit));
    assert!(at(v.plain) < at(v.shown), "post before its comment");
}
