// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Bad bodies travel only as proofs; a peer that sends one plainly, or a
//! false proof, is dropped (SPEC §9.7).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use common::journal::*;
use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::PostRights;
use journal_sync::session::{Local, Misbehavior, Session, SessionError};
use journal_sync::wire::Message;
use peers::*;

/// Alice makes a topic; Carol joins and makes a post with a two-line title.
/// Returns the journal, the bad post, and a good post.
fn forum_with_bad_post() -> (Journal, Id, Id) {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let good = journal.add(CAROL, &new_post(topic), &[carol]);
    let words = Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ]);
    let bad = journal.add_with_content(CAROL, &new_post(topic), &[good], words);
    (journal, bad, good)
}

/// One peer with nothing yet, one with everything.
fn empty_and_full(journal: &Journal, dir: &tempfile::TempDir) -> (Local, Local) {
    let a = peer(journal, &[], &EVERYONE, &dir.path().join("a"));
    let b = peer(
        journal,
        &journal.entries[1..],
        &EVERYONE,
        &dir.path().join("b"),
    );
    (a, b)
}

fn has_proof(local: &Local, entry: Id) -> bool {
    let proofs = &local.store.state().bad_bodies;
    proofs.iter().any(|p| p.entry == entry)
}

fn misbehaved(result: Result<(), (To, SessionError)>, what: Misbehavior) {
    match result {
        Err((To::Opener, SessionError::Misbehaved(found))) => assert_eq!(found, what),
        other => panic!("expected {what:?}, got {other:?}"),
    }
}

#[test]
fn a_bad_body_travels_as_a_proof() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, bad, _) = forum_with_bad_post();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    assert!(has_proof(&b, bad));
    let bad_body = journal.bodies[&journal.body_hash(bad)].clone();
    let mut proofs = 0;
    run(&mut a, &mut b, |_, message| match message {
        Message::Proof { .. } => proofs += 1,
        Message::Bodies { bodies } => assert!(!bodies.contains(&bad_body)),
        _ => {}
    })
    .unwrap();
    assert_eq!(proofs, 1);
    assert!(has_proof(&a, bad), "the proof is kept");
}

#[test]
fn a_bad_body_sent_plainly_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, _, _) = forum_with_bad_post();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    let result = run(&mut a, &mut b, |_, message| {
        if let Message::Proof { body, .. } = message {
            *message = Message::Bodies {
                bodies: vec![body.clone()],
            };
        }
    });
    misbehaved(result, Misbehavior::BadBody);
}

#[test]
fn a_false_proof_drops_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, _, good) = forum_with_bad_post();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    run(&mut a, &mut b, |_, _| {}).unwrap();
    let good_entry = journal.entries.iter().find(|e| e.id == good).unwrap();
    let false_proof = Message::Proof {
        envelope: good_entry.to_bytes(),
        body: journal.bodies[&journal.body_hash(good)].clone(),
    };
    match talk(&mut subscribed(&journal), &mut a, vec![false_proof]) {
        Err(SessionError::Misbehaved(found)) => assert_eq!(found, Misbehavior::FalseProof),
        other => panic!("expected a false proof, got {other:?}"),
    }
}

/// An answering session that a peer has said hello and subscribed to.
fn subscribed(journal: &Journal) -> Session {
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let dir = tempfile::tempdir().unwrap();
    let mut scratch = peer(journal, &[], &EVERYONE, dir.path());
    let start = vec![
        Message::Hello { versions: vec![1] },
        Message::Subscribe {
            journal: journal.id(),
        },
    ];
    talk(&mut session, &mut scratch, start).unwrap();
    session
}

#[test]
fn a_proof_that_does_not_match_is_forged() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, bad, good) = forum_with_bad_post();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    let good_body = journal.bodies[&journal.body_hash(good)].clone();
    assert_ne!(bad, good);
    let result = run(&mut a, &mut b, |_, message| {
        if let Message::Proof { body, .. } = message {
            *body = good_body.clone();
        }
    });
    misbehaved(result, Misbehavior::Forged);
}

#[test]
fn too_many_proofs_drop_the_peer() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, bad, _) = forum_with_bad_post();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    let mut proof = None;
    run(&mut a, &mut b, |_, message| {
        if let Message::Proof { .. } = message {
            proof = Some(message.clone());
        }
    })
    .unwrap();
    assert!(has_proof(&a, bad));
    let proofs = vec![proof.unwrap(); 65];
    match talk(&mut subscribed(&journal), &mut a, proofs) {
        Err(SessionError::Misbehaved(found)) => assert_eq!(found, Misbehavior::TooManyProofs),
        other => panic!("expected too many proofs, got {other:?}"),
    }
}

/// Two edits with the very same body: fine on a post, broken on a comment
/// (a comment has no title). The good one's plain body must not make the
/// honest sender look like it sent the bad one plainly.
#[test]
fn a_shared_body_does_not_blame_an_honest_peer() {
    let mut journal = Journal::new();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = journal.add(ALICE, &new_post(topic), &[topic]);
    let note = journal.add(BOB, &comment(post), &[post]);
    let words = Value::Map(vec![
        (Value::Uint(0), Value::Text("new title".to_string())),
        (Value::Uint(1), Value::Text("new words".to_string())),
    ]);
    // The helper picks each nonce from the entry count, so making both at
    // the same count gives them the same body, as an attacker could.
    let good = journal.add_with_content(ALICE, &edit(post), &[note], words.clone());
    let good_entry = journal.entries.pop().unwrap();
    let bad = journal.add_with_content(BOB, &edit(note), &[note], words);
    journal.entries.push(good_entry);
    assert_eq!(journal.body_hash(good), journal.body_hash(bad));
    let dir = tempfile::tempdir().unwrap();
    let (mut a, mut b) = empty_and_full(&journal, &dir);
    assert!(has_proof(&b, bad));
    run(&mut a, &mut b, |_, _| {}).unwrap();
    assert!(has_proof(&a, bad));
    assert!(a.store.state().accepted.contains_key(&good));
}
