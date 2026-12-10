// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::journal::{
    Admission, Images, JournalFacts, KnobChanges, PostRights, Visibility, build_journal,
    highest_protocol,
};
use journal_core::{Id, JournalError};

#[test]
fn genesis_alone() {
    let journal = Journal::new();
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.id, journal.id());
    assert_eq!(state.founder, ALICE.id());
    let now = state.current();
    assert_eq!(now.knobs, knobs());
    let mut want = vec![ALICE.id(), BOB.id()];
    want.sort();
    assert_eq!(now.admins, want);
    assert!(now.topics.is_empty());
    assert!(state.rejected.is_empty() && state.not_placed.is_empty());
    assert!(!state.needs_newer);
}

#[test]
fn missing_genesis_is_an_error() {
    let mut journal = Journal::new();
    journal.add_on_genesis(ALICE, &set_quota(10));
    let without_genesis = journal.entries[1..].to_vec();
    assert_eq!(
        build_journal(
            &journal.id(),
            &without_genesis,
            &journal.bodies,
            &journal.identities
        ),
        Err(JournalError::NoGenesis)
    );
}

#[test]
fn knob_change_applies() {
    let mut journal = Journal::new();
    journal.add_on_genesis(BOB, &set_quota(10));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.current().knobs.invite_quota, 10);
}

#[test]
fn only_admins_change_knobs() {
    let mut journal = Journal::new();
    let carol = journal.add_on_genesis(CAROL, &set_quota(10));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, carol), Some(JournalError::NotAdmin));
    assert_eq!(state.current().knobs.invite_quota, 5);
}

#[test]
fn different_knobs_at_the_same_time_both_apply() {
    let mut journal = Journal::new();
    journal.add_on_genesis(ALICE, &set_quota(10));
    journal.add_on_genesis(BOB, &set_probation(7));
    let state = assert_same_in_any_order(&journal);
    let now = state.current().knobs;
    assert_eq!((now.invite_quota, now.probation_posts), (10, 7));
}

#[test]
fn same_knob_at_the_same_time_lower_hash_wins() {
    let mut journal = Journal::new();
    let alice = journal.add_on_genesis(ALICE, &set_quota(10));
    let bob = journal.add_on_genesis(BOB, &set_quota(20));
    let want = if alice < bob { 10 } else { 20 };
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.current().knobs.invite_quota, want);
}

#[test]
fn same_image_setting_at_the_same_time_is_order_independent() {
    let mut journal = Journal::new();
    let click = journal.add_on_genesis(
        ALICE,
        &JournalFacts::Knobs(KnobChanges {
            images: Some(Images::Click),
            ..KnobChanges::default()
        }),
    );
    let off = journal.add_on_genesis(
        BOB,
        &JournalFacts::Knobs(KnobChanges {
            images: Some(Images::Off),
            ..KnobChanges::default()
        }),
    );
    let want = if click < off {
        Images::Click
    } else {
        Images::Off
    };
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.current().knobs.images, want);
}

#[test]
fn a_change_that_saw_another_wins_whatever_its_hash() {
    // Try both orders of who goes second, so the later change has the higher
    // hash in at least one run.
    for second in [ALICE, BOB] {
        let first = if second.0 == ALICE.0 { BOB } else { ALICE };
        let mut journal = Journal::new();
        let earlier = journal.add_on_genesis(first, &set_quota(10));
        journal.add(second, &set_quota(20), &[earlier]);
        let state = assert_same_in_any_order(&journal);
        assert_eq!(state.current().knobs.invite_quota, 20);
    }
}

#[test]
fn each_entry_is_judged_by_its_own_past() {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    // Bob had not seen the topic, so for him it doesn't exist yet.
    let blind = journal.add_on_genesis(BOB, &update_topic(topic, None, Some(true)));
    let seen = journal.add(BOB, &update_topic(topic, None, Some(true)), &[topic]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, blind),
        Some(JournalError::UnknownTopic)
    );
    assert!(state.accepted.contains_key(&seen));
    assert!(state.current().topic(&topic).unwrap().archived);
}

#[test]
fn topic_fields_settle_one_at_a_time() {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add(
        ALICE,
        &update_topic(topic, Some(PostRights::Mods), None),
        &[topic],
    );
    journal.add(BOB, &update_topic(topic, None, Some(true)), &[topic]);
    let state = assert_same_in_any_order(&journal);
    let now = state.current();
    let topic = now.topic(&topic).unwrap();
    assert_eq!(topic.post_rights, PostRights::Mods);
    assert!(topic.archived);
}

#[test]
fn only_admins_make_topics() {
    let mut journal = Journal::new();
    let carol = journal.add_on_genesis(CAROL, &new_topic(PostRights::Members));
    let state = assert_same_in_any_order(&journal);
    assert_eq!(rejected_error(&state, carol), Some(JournalError::NotAdmin));
    assert!(state.current().topics.is_empty());
}

#[test]
fn private_journal_cannot_become_open() {
    let mut private = knobs();
    private.visibility = Visibility::Private;
    let mut journal = Journal::with_knobs(private);
    let open = JournalFacts::Knobs(KnobChanges {
        admission: Some(Admission::Open),
        ..KnobChanges::default()
    });
    let id = journal.add_on_genesis(ALICE, &open);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, id),
        Some(JournalError::OpenWhilePrivate)
    );
}

#[test]
fn protocol_must_go_up_by_one() {
    let mut journal = Journal::new();
    let same = JournalFacts::Knobs(KnobChanges {
        protocol: Some(1),
        ..KnobChanges::default()
    });
    let id = journal.add_on_genesis(ALICE, &same);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, id),
        Some(JournalError::ProtocolNotNext)
    );
}

#[test]
fn old_genesis_has_images_off_and_new_genesis_writes_the_knob() {
    let mut old_knobs = knobs();
    old_knobs.protocol = 1;
    let old = Journal::with_knobs(old_knobs);
    let old_state = assert_same_in_any_order(&old);
    assert_eq!(old_state.current().knobs.protocol, 1);
    assert_eq!(old_state.current().knobs.images, Images::Off);

    let new = Journal::new();
    let new_state = assert_same_in_any_order(&new);
    assert_eq!(new_state.current().knobs.protocol, 2);
    assert_eq!(new_state.current().knobs.images, Images::Off);
}

#[test]
fn protocol_upgrade_can_set_images_and_then_change_them() {
    let mut old_knobs = knobs();
    old_knobs.protocol = 1;
    let mut journal = Journal::with_knobs(old_knobs);
    let upgrade = JournalFacts::Knobs(KnobChanges {
        protocol: Some(2),
        images: Some(Images::Click),
        ..KnobChanges::default()
    });
    let upgrade_id = journal.add_on_genesis(ALICE, &upgrade);
    let after_upgrade = journal.add(
        ALICE,
        &JournalFacts::Knobs(KnobChanges {
            images: Some(Images::Off),
            ..KnobChanges::default()
        }),
        &[upgrade_id],
    );
    let state = assert_same_in_any_order(&journal);
    assert!(state.accepted.contains_key(&upgrade_id));
    assert!(state.accepted.contains_key(&after_upgrade));
    assert_eq!(state.current().knobs.images, Images::Off);
}

#[test]
fn images_cannot_be_enabled_before_the_protocol_upgrade() {
    let mut old_knobs = knobs();
    old_knobs.protocol = 1;
    let mut journal = Journal::with_knobs(old_knobs);
    let change = JournalFacts::Knobs(KnobChanges {
        images: Some(Images::Click),
        ..KnobChanges::default()
    });
    let id = journal.add_on_genesis(ALICE, &change);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, id),
        Some(JournalError::ImagesNeedProtocol)
    );
}

#[test]
fn newer_protocol_gets_no_verdict() {
    let mut journal = Journal::new();
    let bump = JournalFacts::Knobs(KnobChanges {
        protocol: Some(3),
        ..KnobChanges::default()
    });
    let bump = journal.add_on_genesis(ALICE, &bump);
    let after = journal.add(BOB, &set_quota(10), &[bump]);
    let state = assert_same_in_any_order(&journal);
    assert!(state.needs_newer);
    assert_eq!(state.not_placed, sorted(vec![bump, after]));
    assert!(state.rejected.is_empty());
}

#[test]
fn highest_protocol_wins() {
    let change = |level| {
        (
            Id::hash_of(&[level]),
            KnobChanges {
                protocol: Some(u16::from(level)),
                ..KnobChanges::default()
            },
        )
    };
    let changes = [change(3), change(2), change(4)];
    assert_eq!(highest_protocol(1, &changes), 4);
    assert_eq!(highest_protocol(1, &[]), 1);
}

#[test]
fn entries_wait_for_missing_parents() {
    let mut journal = Journal::new();
    let first = journal.add_on_genesis(ALICE, &set_quota(10));
    let second = journal.add(ALICE, &set_quota(11), &[first]);
    let third = journal.add(BOB, &set_quota(12), &[second]);
    journal.entries.retain(|entry| entry.id != first);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(state.not_placed, sorted(vec![second, third]));
    assert_eq!(state.current().knobs.invite_quota, 5);
}

#[test]
fn entries_need_a_parent() {
    let mut journal = Journal::new();
    let orphan = journal.add(ALICE, &set_quota(10), &[]);
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, orphan),
        Some(JournalError::NoParents)
    );
}

/// A second journal that differs from `Journal::new()` only in one knob.
fn other_journal() -> Journal {
    let mut other_knobs = knobs();
    other_knobs.invite_quota = 9;
    Journal::with_knobs(other_knobs)
}

#[test]
fn entries_from_another_journal_are_refused() {
    let mut journal = Journal::new();
    let mut other = other_journal();
    assert_ne!(other.id(), journal.id());
    let foreign = other.add_on_genesis(ALICE, &set_quota(9));
    journal.entries.extend(other.entries.clone());
    let state = assert_same_in_any_order(&journal);
    assert_eq!(
        rejected_error(&state, foreign),
        Some(JournalError::WrongLog)
    );
    assert_eq!(
        rejected_error(&state, other.id()),
        Some(JournalError::WrongLog)
    );
}

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids
}
