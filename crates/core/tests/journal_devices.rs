// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::identity::{Action, DeviceKind, JournalScope, build_identity};
use journal_core::journal::{PostRights, build_journal};
use journal_core::{Id, IdentityError, JournalError, SecretKey};

/// An extra device for anyone, with its own key.
fn other_key() -> SecretKey {
    extra_key(0)
}

fn extra_key(n: u8) -> SecretKey {
    SecretKey::from_bytes(&[200 + n; 32])
}

/// `who` gets their usual devices plus extra key 0 with this cert.
fn give_second_device(journal: &mut Journal, who: Person, kind: DeviceKind, actions: &[Action]) {
    give_extra_devices(journal, who, kind, actions, 1);
}

/// `who` gets extra keys 0..count, each with this cert. A refused entry
/// blocks whatever its device signs after it, so separate probes need
/// separate keys.
fn give_extra_devices(
    journal: &mut Journal,
    who: Person,
    kind: DeviceKind,
    actions: &[Action],
    count: u8,
) {
    let extra: Vec<_> = (0..count)
        .map(|n| {
            let mut cert = who.cert(kind, actions);
            cert.device_pub = extra_key(n).public_key();
            cert
        })
        .collect();
    let state = build_identity(&who.id(), &who.log_plus(&extra)).unwrap();
    journal.identities.insert(who.id(), state);
}

/// Alice makes a topic and Carol joins. Returns (journal, topic, Carol's admit).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

fn refused(error: IdentityError) -> Option<JournalError> {
    Some(JournalError::Device(error))
}

#[test]
fn a_missing_identity_log_means_no_verdict_yet() {
    let (mut journal, topic, carol) = forum();
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    journal.identities.remove(&CAROL.id());
    let state = assert_same_in_any_order(&journal);
    assert!(state.not_placed.contains(&carol) && state.not_placed.contains(&post));
    assert!(state.rejected.is_empty());
}

#[test]
fn nothing_is_judged_without_the_founders_identity() {
    let mut journal = Journal::new();
    journal.identities.remove(&ALICE.id());
    assert_eq!(
        build_journal(
            &journal.id(),
            &journal.entries,
            &journal.bodies,
            &journal.identities
        ),
        Err(JournalError::FounderIdentityMissing)
    );
}

#[test]
fn a_key_with_no_cert_is_refused() {
    let (mut journal, topic, carol) = forum();
    let stranger = journal.add_with_key(CAROL, &other_key(), &new_post(topic), &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, stranger),
        refused(IdentityError::NoCertForDevice)
    );
}

#[test]
fn a_web_key_cannot_moderate() {
    let (mut journal, topic, carol) = forum();
    give_second_device(
        &mut journal,
        ALICE,
        DeviceKind::Web,
        &[Action::Post, Action::Comment],
    );
    let post = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add_with_key(ALICE, &other_key(), &comment(post), &[post]);
    let from_web = journal.add_with_key(ALICE, &other_key(), &hide(post, true), &[reply]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, from_web),
        refused(IdentityError::ActionNotGranted)
    );
    assert!(
        state.accepted.contains_key(&reply),
        "web keys can still comment"
    );
}

#[test]
fn a_seed_key_signs_nothing() {
    let (mut journal, topic, carol) = forum();
    give_extra_devices(&mut journal, CAROL, DeviceKind::Seed, &[Action::Sync], 2);
    let post = journal.add_with_key(CAROL, &extra_key(0), &new_post(topic), &[carol]);
    let left = journal.add_with_key(CAROL, &extra_key(1), &leave(), &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, post),
        refused(IdentityError::ActionNotGranted)
    );
    assert_eq!(
        rejected_error(&state, left),
        refused(IdentityError::ActionNotGranted)
    );
}

#[test]
fn each_entry_needs_its_own_action() {
    let (mut journal, topic, carol) = forum();
    give_extra_devices(&mut journal, CAROL, DeviceKind::App, &[Action::Post], 3);
    let post = journal.add_with_key(CAROL, &extra_key(0), &new_post(topic), &[carol]);
    let reply = journal.add_with_key(CAROL, &extra_key(1), &comment(post), &[post]);
    let starred = journal.add_with_key(CAROL, &extra_key(2), &star(post, true), &[post]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&post));
    assert_eq!(
        rejected_error(&state, reply),
        refused(IdentityError::ActionNotGranted)
    );
    assert_eq!(
        rejected_error(&state, starred),
        refused(IdentityError::ActionNotGranted)
    );
}

#[test]
fn any_one_action_lets_you_leave_or_step_down() {
    let (mut journal, _, carol) = forum();
    give_second_device(&mut journal, CAROL, DeviceKind::App, &[Action::Star]);
    let left = journal.add_with_key(CAROL, &other_key(), &leave(), &[carol]);
    give_second_device(&mut journal, BOB, DeviceKind::App, &[Action::Star]);
    let down = journal.add_with_key(
        BOB,
        &other_key(),
        &step_down(BOB, journal_core::journal::Role::Admin),
        &[carol],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&left) && state.accepted.contains_key(&down));
}

#[test]
fn revoking_your_own_invite_needs_only_invite() {
    let (mut journal, _, carol) = forum();
    give_second_device(&mut journal, CAROL, DeviceKind::Web, &[Action::Invite]);
    let invite = journal.add(CAROL, &new_invite(2, 1), &[carol]);
    let back = journal.add_with_key(CAROL, &other_key(), &revoke_invite(invite, None), &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&back));
}

#[test]
fn a_cert_for_other_journals_does_not_count_here() {
    let (mut journal, topic, carol) = forum();
    let mut elsewhere = CAROL.cert(DeviceKind::App, &ALL_ACTIONS);
    elsewhere.device_pub = other_key().public_key();
    elsewhere.journals = JournalScope::Only(vec![Id::hash_of(b"another journal")]);
    let log = CAROL.log_plus(&[elsewhere]);
    journal
        .identities
        .insert(CAROL.id(), build_identity(&CAROL.id(), &log).unwrap());
    let post = journal.add_with_key(CAROL, &other_key(), &new_post(topic), &[carol]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, post),
        refused(IdentityError::JournalNotCovered)
    );
}

#[test]
fn founding_needs_a_key_that_may_moderate() {
    let mut journal = Journal::new();
    let mut identities = everyone();
    let no_moderate: Vec<Action> = ALL_ACTIONS
        .iter()
        .copied()
        .filter(|a| *a != Action::Moderate)
        .collect();
    // Every one of Alice's devices lacks `moderate`.
    let certs: Vec<_> = (0..DEVICES)
        .map(|n| {
            let mut cert = ALICE.cert(DeviceKind::App, &no_moderate);
            cert.device_pub = ALICE.device(n).public_key();
            cert
        })
        .collect();
    let log = ALICE.log_with(&certs);
    identities.insert(ALICE.id(), build_identity(&ALICE.id(), &log).unwrap());
    journal.identities = identities;
    assert_eq!(
        build_journal(
            &journal.id(),
            &journal.entries,
            &journal.bodies,
            &journal.identities
        ),
        Err(JournalError::Device(IdentityError::ActionNotGranted))
    );
}

#[test]
fn joining_needs_a_key_that_may_post() {
    let mut journal = Journal::without_probation();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    give_second_device(&mut journal, CAROL, DeviceKind::App, &[Action::Star]);
    let admit = admit_with(journal.id(), invite, 1, CAROL);
    let joined = journal.add_with_key(CAROL, &other_key(), &admit, &[invite]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, joined),
        refused(IdentityError::ActionNotGranted)
    );
}
