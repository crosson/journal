// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Peers that break the protocol get dropped; peers that ask for what they
//! may not have get nothing (SPEC §14.7, §14.9).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use common::forum::*;
use common::journal::*;
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_core::{Id, SecretKey};
use journal_sync::session::{Local, Misbehavior, Session, SessionError};
use journal_sync::wire::{Message, Part};
use peers::*;

fn hello() -> Message {
    Message::Hello { versions: vec![1] }
}

fn misbehaved(result: Result<(), (To, SessionError)>, side: To, what: Misbehavior) {
    match result {
        Err((to, SessionError::Misbehaved(found))) => {
            assert_eq!((to, found), (side, what));
        }
        other => panic!("expected {what:?} at {side:?}, got {other:?}"),
    }
}

/// A peer with half the forum, and one with all of it.
fn half_and_full(dir: &tempfile::TempDir) -> (Journal, Local, Local) {
    let journal = busy_forum(3, 40);
    let half = journal.entries.len() / 2;
    let a = peer(
        &journal,
        &journal.entries[1..half],
        &EVERYONE,
        &dir.path().join("a"),
    );
    let b = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("b"),
    );
    (journal, a, b)
}

#[test]
fn a_forged_entry_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut a, mut b) = half_and_full(&dir);
    let result = run(&mut a, &mut b, |to, message| {
        if let (To::Opener, Message::Entries { envelopes }) = (to, message)
            && let Some(last) = envelopes[0].last_mut()
        {
            *last ^= 1;
        }
    });
    misbehaved(result, To::Opener, Misbehavior::Forged);
}

#[test]
fn a_body_that_matches_nothing_asked_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut a, mut b) = half_and_full(&dir);
    let result = run(&mut a, &mut b, |to, message| {
        if let (To::Opener, Message::Bodies { bodies }) = (to, message) {
            bodies[0].push(b'!');
        }
    });
    misbehaved(result, To::Opener, Misbehavior::Unsolicited);
}

#[test]
fn an_entry_never_asked_for_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut a, mut b) = half_and_full(&dir);
    // The genesis is real and well signed, but nobody asked for it.
    let genesis = journal.entries[0].to_bytes();
    let result = run(&mut a, &mut b, |to, message| {
        if let (To::Opener, Message::Entries { envelopes }) = (to, message) {
            envelopes.push(genesis.clone());
        }
    });
    misbehaved(result, To::Opener, Misbehavior::Unsolicited);
}

#[test]
fn gone_for_something_never_asked_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut a, mut b) = half_and_full(&dir);
    let result = run(&mut a, &mut b, |to, message| {
        if to == To::Opener && matches!(message, Message::Bodies { .. }) {
            *message = Message::Gone {
                ids: vec![Id::hash_of(b"never asked")],
            };
        }
    });
    misbehaved(result, To::Opener, Misbehavior::Unsolicited);
}

/// A full peer, and a new member who has only Alice's log.
fn new_member(dir: &tempfile::TempDir) -> (Local, Local) {
    let journal = busy_forum(4, 30);
    let new = peer(&journal, &[], &[ALICE], &dir.path().join("new"));
    let full = peer(
        &journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("full"),
    );
    (new, full)
}

#[test]
fn a_log_entry_from_another_log_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut new, mut full) = new_member(&dir);
    let alice = ALICE.log()[0].to_bytes();
    let result = run(&mut new, &mut full, |to, message| {
        if let (To::Opener, Message::Log { entries, .. }) = (to, message) {
            entries[0] = alice.clone();
        }
    });
    misbehaved(result, To::Opener, Misbehavior::NotInLog);
}

#[test]
fn a_log_that_is_too_long_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut new, mut full) = new_member(&dir);
    let result = run(&mut new, &mut full, |to, message| {
        if let (To::Opener, Message::Log { entries, .. }) = (to, message) {
            let first = entries[0].clone();
            entries.resize(1001, first);
        }
    });
    misbehaved(result, To::Opener, Misbehavior::LogTooLong);
}

#[test]
fn messages_out_of_order_drop_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, _, mut b) = half_and_full(&dir);
    let reconcile = Message::Reconcile { data: vec![0x61] };
    let subscribe = Message::Subscribe {
        journal: journal.id(),
    };
    let cases = vec![
        vec![subscribe.clone()],
        vec![hello(), reconcile.clone()],
        vec![hello(), subscribe.clone(), subscribe.clone()],
        vec![hello(), subscribe.clone(), hello()],
        vec![hello(), Message::Subscribed],
        vec![hello(), subscribe.clone(), Message::Done, Message::Done],
    ];
    for (n, messages) in cases.into_iter().enumerate() {
        let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
        let result = talk(&mut session, &mut b, messages);
        assert!(
            matches!(
                result,
                Err(SessionError::Misbehaved(Misbehavior::OutOfOrder))
            ),
            "case {n}: {result:?}"
        );
        assert!(session.is_closed());
    }
}

#[test]
fn an_unknown_journal_gets_no_journal() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, mut b) = half_and_full(&dir);
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let other = Message::Subscribe {
        journal: Id::hash_of(b"some other journal"),
    };
    let out = talk(&mut session, &mut b, vec![hello(), other]).unwrap();
    assert_eq!(out.last(), Some(&Message::NoJournal));
    assert!(session.is_closed());
}

#[test]
fn no_shared_version_says_bye() {
    let dir = tempfile::tempdir().unwrap();
    let (_, _, mut b) = half_and_full(&dir);
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let newer = Message::Hello { versions: vec![99] };
    assert_eq!(
        talk(&mut session, &mut b, vec![newer]).unwrap(),
        vec![Message::Bye]
    );
    assert!(session.is_closed());
}

#[test]
/// Without an identity of our own we can't prove we belong, so we share
/// nothing.
fn a_private_journal_we_cannot_log_in_to_shares_nothing() {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add_with_words(ALICE, &new_post(topic), &[topic], "members only");
    let dir = tempfile::tempdir().unwrap();
    let mut b = peer(&journal, &journal.entries[1..], &EVERYONE, dir.path());
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let ask = vec![
        hello(),
        Message::Subscribe {
            journal: journal.id(),
        },
    ];
    let out = talk(&mut session, &mut b, ask).unwrap();
    assert_eq!(out, vec![hello(), Message::NoJournal]);
    assert!(session.is_closed());
    // Even asking straight for an entry gets nothing.
    let want = Message::Want {
        part: Part::Envelope,
        ids: vec![topic],
    };
    assert_eq!(talk(&mut session, &mut b, vec![want]).unwrap(), vec![]);
}

#[test]
fn too_many_refused_entries_drop_the_peer() {
    let mut journal = busy_forum(5, 0);
    let topic = journal.entries[1].id;
    let start = journal.entries.len();
    // Dave signs with keys his log never certified: each is refused.
    for n in 0..1001u32 {
        let mut seed = [9u8; 32];
        seed[..4].copy_from_slice(&n.to_be_bytes());
        journal.add_with_key(
            DAVE,
            &SecretKey::from_bytes(&seed),
            &new_post(topic),
            &[topic],
        );
    }
    let bad = &journal.entries[start..];
    let dir = tempfile::tempdir().unwrap();
    let mut b = peer(&journal, &journal.entries[1..start], &EVERYONE, dir.path());
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let subscribe = Message::Subscribe {
        journal: journal.id(),
    };
    talk(&mut session, &mut b, vec![hello(), subscribe]).unwrap();
    let announce: Vec<Message> = bad
        .chunks(512)
        .map(|chunk| Message::Announce {
            ids: chunk.iter().map(|e| e.id).collect(),
        })
        .collect();
    let wants = talk(&mut session, &mut b, announce).unwrap();
    assert!(wants.iter().all(|m| matches!(m, Message::Want { .. })));
    let entries: Vec<Message> = bad
        .chunks(512)
        .map(|chunk| Message::Entries {
            envelopes: chunk.iter().map(|e| e.to_bytes()).collect(),
        })
        .collect();
    let result = talk(&mut session, &mut b, entries);
    assert!(
        matches!(
            result,
            Err(SessionError::Misbehaved(Misbehavior::TooManyRefused))
        ),
        "{result:?}"
    );
}

/// The opener says DONE first, after reconciling; an answerer that jumps in
/// first is out of order.
#[test]
fn done_before_the_opener_is_out_of_order() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut a, _) = half_and_full(&dir);
    let (mut session, _) = Session::open(journal.id(), nodes(OPENER_NODE, ANSWERER_NODE));
    let result = talk(
        &mut session,
        &mut a,
        vec![hello(), Message::Subscribed, Message::Done],
    );
    assert!(
        matches!(
            result,
            Err(SessionError::Misbehaved(Misbehavior::OutOfOrder))
        ),
        "{result:?}"
    );
}
