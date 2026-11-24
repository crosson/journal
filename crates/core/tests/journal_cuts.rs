// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::identity::{IdentityFacts, build_identity};
use journal_core::journal::{
    JournalFacts, JournalState, LeaveCut, Past, PostRights, Removal, removal,
};
use journal_core::{Id, JournalError};

/// Alice makes a topic; Carol and Dave join. Returns (journal, topic, last admit).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 2), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let dave = journal.add(DAVE, &admit_with(journal.id(), invite, 1, DAVE), &[carol]);
    (journal, topic, dave)
}

fn all(state: &JournalState) -> Past {
    state.everything()
}

fn void(state: &JournalState, id: Id) -> bool {
    state.links.contains_key(&id) && !state.accepted.contains_key(&id)
}

#[test]
fn a_revoke_voids_what_was_written_at_the_same_moment() {
    let (mut journal, topic, start) = forum();
    let seen = journal.add(CAROL, &new_post(topic), &[start]);
    let revoke = journal.add(ALICE, &revoke_member(CAROL, false), &[seen]);
    let unseen = journal.add(CAROL, &new_post(topic), &[seen]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&seen), "the revoke saw it");
    assert!(state.accepted.contains_key(&revoke));
    assert!(
        void(&state, unseen),
        "written while the revoke was on its way"
    );
}

#[test]
fn honest_entries_built_on_void_ones_still_stand() {
    let (mut journal, topic, start) = forum();
    journal.add(ALICE, &revoke_member(CAROL, false), &[start]);
    let spam = journal.add(CAROL, &new_post(topic), &[start]);
    let bobs = journal.add(BOB, &new_post(topic), &[spam]);
    let reply = journal.add(BOB, &comment(spam), &[spam]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, spam));
    assert!(state.accepted.contains_key(&bobs));
    assert_eq!(
        rejected_error(&state, reply),
        Some(JournalError::UnknownPost)
    );
}

#[test]
fn a_branch_revoke_voids_the_branch_too() {
    let (mut journal, topic, start) = forum();
    let invite = journal.add(CAROL, &new_invite(2, 1), &[start]);
    let erin = journal.add(ERIN, &admit_with(journal.id(), invite, 2, ERIN), &[invite]);
    journal.add(ALICE, &revoke_member(CAROL, true), &[erin]);
    let erins = journal.add(ERIN, &new_post(topic), &[erin]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, erins));
}

#[test]
fn a_revoke_voids_admits_through_their_invites() {
    let (mut journal, _, start) = forum();
    let invite = journal.add(CAROL, &new_invite(2, 1), &[start]);
    journal.add(ALICE, &revoke_member(CAROL, false), &[invite]);
    let erin = journal.add(ERIN, &admit_with(journal.id(), invite, 2, ERIN), &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, erin));
    assert!(!state.current().is_member(&ERIN.id()));
}

#[test]
fn leaving_keeps_only_what_the_cut_lists() {
    let (mut journal, topic, start) = forum();
    let laptop = CAROL.key();
    let listed = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[start]);
    let unlisted = journal.add(CAROL, &new_post(topic), &[start]);
    let cut = vec![LeaveCut {
        signer: laptop.public_key(),
        seq: 0,
    }];
    let leave = JournalFacts::MemberLeave {
        delete_content: false,
        cut,
    };
    journal.add(CAROL, &leave, &[start]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&listed), "listed in the cut");
    assert!(void(&state, unlisted));
}

#[test]
fn removing_a_mod_voids_mod_work_done_at_the_same_moment() {
    let (mut journal, topic, start) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[start]);
    let grant = journal.add(ALICE, &grant_mod(CAROL), &[post]);
    journal.add(ALICE, &remove_mod(CAROL), &[grant]);
    let hidden = journal.add(CAROL, &hide(post, true), &[grant]);
    let reply = journal.add(CAROL, &comment(post), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, hidden));
    assert!(!state.is_hidden(&post, &all(&state)));
    assert!(
        state.accepted.contains_key(&reply),
        "a comment never needed the role"
    );
}

#[test]
fn losing_one_role_keeps_what_the_other_role_allows() {
    let (mut journal, topic, start) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[start]);
    let grant = journal.add(ALICE, &grant_mod(BOB), &[post]);
    journal.add(ALICE, &remove_mod(BOB), &[grant]);
    let hidden = journal.add(BOB, &hide(post, true), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert!(
        state.accepted.contains_key(&hidden),
        "Bob is still an admin"
    );
}

#[test]
fn a_lock_voids_comments_made_at_the_same_moment() {
    let (mut journal, topic, start) = forum();
    let post = journal.add(DAVE, &new_post(topic), &[start]);
    let seen = journal.add(CAROL, &comment(post), &[post]);
    journal.add(ALICE, &lock(post, true), &[seen]);
    let unseen = journal.add(BOB, &comment(post), &[seen]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&seen));
    assert!(void(&state, unseen));
}

#[test]
fn an_invite_revoke_voids_admits_at_the_same_moment() {
    let (mut journal, _, start) = forum();
    let invite = journal.add(ALICE, &new_invite(2, 1), &[start]);
    journal.add(ALICE, &revoke_invite(invite, None), &[invite]);
    let erin = journal.add(ERIN, &admit_with(journal.id(), invite, 2, ERIN), &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, erin));
}

#[test]
fn a_voided_revocation_never_takes_effect() {
    // Carol, a mod, revokes Dave just as Alice removes Carol's role.
    let (mut journal, _, start) = forum();
    let grant = journal.add(ALICE, &grant_mod(CAROL), &[start]);
    journal.add(ALICE, &remove_mod(CAROL), &[grant]);
    let carols = journal.add(CAROL, &revoke_member(DAVE, false), &[grant]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, carols));
    assert!(state.current().is_member(&DAVE.id()), "Dave stays");
}

#[test]
fn mutual_admin_removal_has_one_winner() {
    let admins = [ALICE.id(), BOB.id(), CAROL.id()];
    let mut journal = Journal::with_admins(&admins, knobs());
    let genesis = journal.id();
    let a = journal.add(
        ALICE,
        &approved(genesis, remove_admin(BOB, 1), &[CAROL]),
        &[genesis],
    );
    let b = journal.add(
        BOB,
        &approved(genesis, remove_admin(ALICE, 2), &[CAROL]),
        &[genesis],
    );
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    assert_ne!(
        now.is_admin(&ALICE.id()),
        now.is_admin(&BOB.id()),
        "exactly one wins"
    );
    let (winner, loser) = if a < b { (a, b) } else { (b, a) };
    assert!(state.accepted.contains_key(&winner) && void(&state, loser));
}

/// Carol's usual identity, plus these entries.
fn carol_then(journal: &mut Journal, more: &[IdentityFacts]) {
    let log = CAROL.log_then(more);
    let state = build_identity(&CAROL.id(), &log).unwrap();
    journal.identities.insert(CAROL.id(), state);
}

#[test]
fn a_device_revoke_keeps_only_what_its_cut_covers() {
    let (mut journal, topic, start) = forum();
    let laptop = CAROL.key();
    let good = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[start]);
    let stolen = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[good]);
    let revoke = IdentityFacts::DeviceRevoke {
        cert: CAROL.cert_id(0),
        cut: vec![good],
    };
    carol_then(&mut journal, &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&good));
    assert!(void(&state, stolen));
}

#[test]
fn an_admin_may_prune_a_void_entry() {
    let (mut journal, topic, start) = forum();
    let laptop = CAROL.key();
    let good = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[start]);
    let stolen = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[good]);
    let by_admin = journal.add(ALICE, &prune(stolen), &[stolen]);
    let by_member = journal.add(DAVE, &prune(stolen), &[stolen]);
    let revoke = IdentityFacts::DeviceRevoke {
        cert: CAROL.cert_id(0),
        cut: vec![good],
    };
    carol_then(&mut journal, &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, stolen));
    assert!(state.accepted.contains_key(&by_admin));
    assert!(rejected_error(&state, by_member).is_some());
    let all = state.everything();
    assert_eq!(removal(&state, &stolen, &all), Some(Removal::Pruned));
}

#[test]
fn a_cut_that_names_nothing_here_voids_the_device_here() {
    let (mut journal, topic, start) = forum();
    let laptop = CAROL.key();
    let post = journal.add_with_key(CAROL, &laptop, &new_post(topic), &[start]);
    let revoke = IdentityFacts::DeviceRevoke {
        cert: CAROL.cert_id(0),
        cut: vec![Id::hash_of(b"an entry in some other journal")],
    };
    carol_then(&mut journal, &[revoke]);
    let state = assert_same_in_any_order(&journal);
    assert!(void(&state, post));
}

#[test]
fn retiring_cuts_every_device() {
    let (mut journal, topic, start) = forum();
    let before = journal.add(CAROL, &new_post(topic), &[start]);
    let after = journal.add(CAROL, &new_post(topic), &[before]);
    carol_then(&mut journal, &[IdentityFacts::Retire { cut: vec![before] }]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&before));
    assert!(void(&state, after));
}
