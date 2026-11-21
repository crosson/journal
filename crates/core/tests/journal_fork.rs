// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::identity::{IdentityFacts, build_identity};
use journal_core::journal::{
    JournalChecker, JournalState, MAX_FORK_DEPTH, Parent, ParentKind, PostRights, Visibility,
    build_journal,
};
use journal_core::{Id, JournalError};

/// The RC Club. Alice and Bob are admins. Carol joined (on probation) and
/// posted once, approved. Dave joined and is a mod. Returns the club, the
/// topic, Carol's post, and the last entry.
struct Club {
    journal: Journal,
    topic: Id,
    carol_post: Id,
    last: Id,
}

fn club() -> Club {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 5), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    let made_mod = journal.add(ALICE, &grant_mod(DAVE), &[dave]);
    let carol_post = journal.add(CAROL, &new_post(topic), &[made_mod]);
    let last = journal.add(ALICE, &approve(carol_post), &[carol_post]);
    Club {
        journal,
        topic,
        carol_post,
        last,
    }
}

/// Erin forks the club at its last entry and is the only admin.
fn erin_forks(club: &Club) -> Journal {
    club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[club.last])
}

fn void(state: &JournalState, id: Id) -> bool {
    state.links.contains_key(&id)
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

#[test]
fn a_fork_carries_members_topics_and_posts() {
    let club = club();
    let fork = erin_forks(&club);
    let state = assert_same_in_any_order(&fork);
    let now = state.current();
    for person in [ALICE, BOB, CAROL, DAVE, ERIN] {
        assert!(now.is_member(&person.id()), "member {}", person.0);
    }
    assert!(now.topic(&club.topic).is_some());
    assert!(state.accepted.contains_key(&club.carol_post));
    assert!(state.inherited.contains(&club.carol_post));
    assert!(state.rejected.is_empty());
}

#[test]
fn a_fork_has_fresh_admins_and_no_mods() {
    let club = club();
    let mut fork = erin_forks(&club);
    let genesis = fork.id();
    let by_alice = fork.add(ALICE, &hide(club.carol_post, true), &[genesis]);
    let by_dave = fork.add(DAVE, &hide(club.carol_post, true), &[genesis]);
    let by_erin = fork.add(ERIN, &hide(club.carol_post, true), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    let now = state.current();
    assert_eq!(now.admins, vec![ERIN.id()]);
    assert!(now.mods.is_empty());
    assert!(rejected_error(&state, by_alice).is_some());
    assert!(rejected_error(&state, by_dave).is_some());
    assert!(state.accepted.contains_key(&by_erin));
}

#[test]
fn the_parents_later_entries_never_reach_the_fork() {
    let mut club = club();
    let fork_before = erin_forks(&club);
    let later_post = club.journal.add(CAROL, &new_post(club.topic), &[club.last]);
    let revoke = club
        .journal
        .add(ALICE, &revoke_member(CAROL, false), &[later_post]);
    // A peer hands the fork the parent's later entries anyway.
    let mut fork = fork_before.clone();
    let later: Vec<_> = club
        .journal
        .entries
        .iter()
        .filter(|e| e.id == later_post || e.id == revoke)
        .cloned()
        .collect();
    fork.entries.extend(later);
    let state = assert_same_in_any_order(&fork);
    assert_eq!(
        rejected_error(&state, later_post),
        Some(JournalError::WrongLog)
    );
    assert_eq!(rejected_error(&state, revoke), Some(JournalError::WrongLog));
    assert!(state.current().is_member(&CAROL.id()));
}

#[test]
fn the_forks_revocations_never_void_inherited_entries() {
    let club = club();
    let mut fork = erin_forks(&club);
    let genesis = fork.id();
    fork.add(ERIN, &revoke_member(CAROL, false), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    assert!(!state.current().is_member(&CAROL.id()));
    assert!(state.accepted.contains_key(&club.carol_post));
}

#[test]
fn probation_carries_over_as_it_was() {
    let club = club();
    let mut fork = erin_forks(&club);
    let state = fork.build();
    let carol = *state.current().member(&CAROL.id()).unwrap();
    assert!(!carol.graduated, "one approved post of three");
    // Two more approved posts in the fork, and her parent post still counts.
    let mut last = fork.id();
    for _ in 0..2 {
        let post = fork.add(CAROL, &new_post(club.topic), &[last]);
        last = fork.add(ERIN, &approve(post), &[post]);
    }
    let state = assert_same_in_any_order(&fork);
    assert!(state.current().member(&CAROL.id()).unwrap().graduated);
}

#[test]
fn devices_start_again_at_zero_in_a_fork() {
    let mut club = club();
    let laptop = CAROL.key();
    let first = club
        .journal
        .add_with_key(CAROL, &laptop, &new_post(club.topic), &[club.last]);
    let mut fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[first]);
    let genesis = fork.id();
    let fresh = fork.add_with_key(CAROL, &laptop, &new_post(club.topic), &[genesis]);
    let carried_on = fork.add_custom(
        CAROL,
        &laptop,
        &new_post(club.topic),
        &[genesis],
        1,
        Some(first),
    );
    let state = assert_same_in_any_order(&fork);
    assert!(state.accepted.contains_key(&fresh));
    assert_eq!(
        rejected_error(&state, carried_on),
        Some(JournalError::BadChain)
    );
    assert!(state.forks.is_empty(), "seq 0 in both is not a fork proof");
}

#[test]
fn fork_entries_link_only_to_fork_entries() {
    let club = club();
    let mut fork = erin_forks(&club);
    let outside = fork.add(CAROL, &comment(club.carol_post), &[club.carol_post]);
    let inside = fork.add(CAROL, &comment(club.carol_post), &[fork.id()]);
    let state = assert_same_in_any_order(&fork);
    assert_eq!(
        rejected_error(&state, outside),
        Some(JournalError::LinksOutsideFork)
    );
    assert!(state.accepted.contains_key(&inside));
}

#[test]
fn invites_made_before_the_split_dont_work() {
    let mut club = club();
    let old_invite = club.journal.add(ALICE, &new_invite(2, 5), &[club.last]);
    let mut fork = club
        .journal
        .fork(ERIN, &[ERIN.id()], knobs(), &[old_invite]);
    let genesis = fork.id();
    let with_old = fork.add(
        MALLORY,
        &admit_with(fork.id(), old_invite, 2, MALLORY),
        &[genesis],
    );
    let new_invite_id = fork.add(ERIN, &new_invite(3, 1), &[genesis]);
    let with_new = fork.add(
        MALLORY,
        &admit_with(fork.id(), new_invite_id, 3, MALLORY),
        &[new_invite_id],
    );
    let state = assert_same_in_any_order(&fork);
    assert_eq!(
        rejected_error(&state, with_old),
        Some(JournalError::InheritedInvite)
    );
    assert!(state.accepted.contains_key(&with_new));
}

#[test]
fn authors_keep_control_of_their_inherited_words() {
    let club = club();
    let mut fork = erin_forks(&club);
    let genesis = fork.id();
    let by_bob = fork.add(BOB, &delete(club.carol_post), &[genesis]);
    let by_carol = fork.add(CAROL, &delete(club.carol_post), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    assert!(rejected_error(&state, by_bob).is_some());
    assert!(state.accepted.contains_key(&by_carol));
}

#[test]
fn a_void_split_head_is_inherited_as_void() {
    let mut club = club();
    let laptop = CAROL.key();
    let first = club
        .journal
        .add_with_key(CAROL, &laptop, &new_post(club.topic), &[club.last]);
    let twin =
        club.journal
            .add_custom(CAROL, &laptop, &new_post(club.topic), &[club.last], 0, None);
    let fork = club
        .journal
        .fork(ERIN, &[ERIN.id()], knobs(), &[first, twin]);
    let state = assert_same_in_any_order(&fork);
    assert!(void(&state, first) && void(&state, twin));
    assert!(state.current().is_admin(&ERIN.id()));
}

#[test]
fn a_device_revoke_cuts_inherited_entries_too() {
    let mut club = club();
    let laptop = CAROL.key();
    let good = club
        .journal
        .add_with_key(CAROL, &laptop, &new_post(club.topic), &[club.last]);
    let stolen = club
        .journal
        .add_with_key(CAROL, &laptop, &new_post(club.topic), &[good]);
    let mut fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[stolen]);
    let genesis = fork.id();
    let in_fork = fork.add_with_key(CAROL, &laptop, &new_post(club.topic), &[genesis]);
    let revoke = IdentityFacts::DeviceRevoke {
        cert: CAROL.cert_id(0),
        cut: vec![good],
    };
    let log = CAROL.log_then(&[revoke]);
    fork.identities
        .insert(CAROL.id(), build_identity(&CAROL.id(), &log).unwrap());
    let state = assert_same_in_any_order(&fork);
    assert!(state.accepted.contains_key(&good));
    assert!(void(&state, stolen));
    assert!(void(&state, in_fork));
}

#[test]
fn a_fork_waits_for_its_parents_history() {
    let club = club();
    let mut fork = erin_forks(&club);
    fork.entries.retain(|e| e.id != club.last);
    assert_eq!(build_error(&fork), JournalError::ParentHistoryMissing);

    let mut fork = erin_forks(&club);
    fork.entries.retain(|e| e.id != club.carol_post);
    assert_eq!(build_error(&fork), JournalError::ParentHistoryMissing);
}

#[test]
fn a_split_head_the_parent_rejected_is_no_split() {
    let mut club = club();
    let stranger = club
        .journal
        .add(MALLORY, &new_post(club.topic), &[club.last]);
    let fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[stranger]);
    assert_eq!(build_error(&fork), JournalError::SplitNotPlaced);
}

#[test]
fn split_heads_must_be_the_parents_own() {
    let club = club();
    let other = Journal::with_admins(&[ALICE.id()], knobs());
    let wrong = Parent {
        journal: club.journal.id(),
        split: vec![other.id()],
        kind: ParentKind::Fork,
    };
    let mut fork = club.journal.fork_with(ERIN, &[ERIN.id()], knobs(), wrong);
    fork.entries.extend(other.entries.iter().cloned());
    assert_eq!(build_error(&fork), JournalError::SplitOutsideParent);
}

#[test]
fn a_private_journal_forks_only_to_private() {
    let mut private = knobs();
    private.visibility = Visibility::Private;
    let parent = Journal::with_knobs(private);
    let public_fork = parent.fork(ERIN, &[ERIN.id()], knobs(), &[parent.id()]);
    assert_eq!(build_error(&public_fork), JournalError::ForkMustBePrivate);
    let private_fork = parent.fork(ERIN, &[ERIN.id()], private, &[parent.id()]);
    assert_same_in_any_order(&private_fork);

    let public = Journal::new();
    let going_private = public.fork(ERIN, &[ERIN.id()], private, &[public.id()]);
    assert_same_in_any_order(&going_private);
}

#[test]
fn a_fork_of_a_fork_carries_both_histories() {
    let club = club();
    let mut first = erin_forks(&club);
    let genesis = first.id();
    let invite = first.add(ERIN, &new_invite(4, 1), &[genesis]);
    let mallory = first.add(
        MALLORY,
        &admit_with(first.id(), invite, 4, MALLORY),
        &[invite],
    );
    let second = first.fork(BOB, &[BOB.id()], knobs(), &[mallory]);
    let state = assert_same_in_any_order(&second);
    let now = state.current();
    for person in [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY] {
        assert!(now.is_member(&person.id()), "member {}", person.0);
    }
    assert_eq!(now.admins, vec![BOB.id()]);
    assert!(state.accepted.contains_key(&club.carol_post));
}

#[test]
fn forks_of_forks_stop_at_the_limit() {
    // Founders take turns, so nobody runs out of test devices.
    let founders = [ALICE, BOB, CAROL, DAVE, MALLORY, ERIN];
    let founder = |n: usize| founders[n % founders.len()];
    let mut line = Journal::new();
    for n in 0..MAX_FORK_DEPTH {
        let who = founder(n);
        line = line.fork(who, &[who.id()], knobs(), &[line.id()]);
    }
    assert!(build_journal(&line.id(), &line.entries, &line.bodies, &line.identities).is_ok());
    let who = founder(MAX_FORK_DEPTH);
    let too_deep = line.fork(who, &[who.id()], knobs(), &[line.id()]);
    assert_eq!(build_error(&too_deep), JournalError::ForkTooDeep);
}

#[test]
fn successors_are_not_supported_yet() {
    let club = club();
    let parent = Parent {
        journal: club.journal.id(),
        split: vec![club.last],
        kind: ParentKind::Successor,
    };
    let successor = club.journal.fork_with(ERIN, &[ERIN.id()], knobs(), parent);
    assert_eq!(build_error(&successor), JournalError::SuccessorNotYet);
}

#[test]
fn the_forks_own_knobs_win_over_the_parents_changes() {
    let mut club = club();
    let raised = club.journal.add(ALICE, &set_probation(10), &[club.last]);
    let fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[raised]);
    let state = assert_same_in_any_order(&fork);
    assert_eq!(state.current().knobs.probation_posts, 3);
}

#[test]
fn invite_seats_used_in_the_parent_dont_count() {
    let mut club = club();
    // Dave is a mod in the club, so he may invite past the quota there.
    let big = club.journal.add(DAVE, &new_invite(5, 5), &[club.last]);
    let mut fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[big]);
    let genesis = fork.id();
    let fresh = fork.add(DAVE, &new_invite(6, 5), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    assert!(state.accepted.contains_key(&fresh));
}

#[test]
fn an_inherited_hidden_post_stays_covered_after_unhide() {
    let mut club = club();
    let hidden = club
        .journal
        .add(ALICE, &hide(club.carol_post, true), &[club.last]);
    club.journal.drop_body(club.carol_post);
    let mut fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[hidden]);
    let genesis = fork.id();
    let unhide = fork.add(ERIN, &hide(club.carol_post, false), &[genesis]);
    let state = assert_same_in_any_order(&fork);
    assert!(state.accepted.contains_key(&unhide));
    assert!(state.accepted.contains_key(&club.carol_post));
    assert!(state.not_placed.is_empty());
}

#[test]
fn a_device_starting_again_needs_no_full_check() {
    let mut club = club();
    let laptop = CAROL.key();
    let first = club
        .journal
        .add_with_key(CAROL, &laptop, &new_post(club.topic), &[club.last]);
    let mut fork = club.journal.fork(ERIN, &[ERIN.id()], knobs(), &[first]);
    let genesis = fork.id();
    let start = fork.entries.clone();
    fork.add_with_key(CAROL, &laptop, &new_post(club.topic), &[genesis]);
    let mut checker =
        JournalChecker::new(&fork.id(), &start, &fork.bodies, &fork.identities).unwrap();
    let last = fork.entries.last().unwrap().clone();
    checker
        .add(&[last], &[], &fork.bodies, &fork.identities)
        .unwrap();
    assert_eq!(checker.full_checks(), 1);
}
