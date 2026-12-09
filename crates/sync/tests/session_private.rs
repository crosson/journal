// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Private journals: members log in to each other, and nobody else gets a
//! thing (SPEC §14.7).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::identity::{Action, DeviceKind, IdentityFacts};
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_core::{Challenge, Id, SecretKey, SignedEnvelope};
use journal_store::JournalStore;
use journal_sync::session::{Local, Me, Misbehavior, Session, SessionError};
use journal_sync::wire::Message;
use peers::*;

/// Alice and Bob are admins; Carol joined with an invite. A few posts.
fn private_forum() -> Journal {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    knobs.probation_posts = 0;
    let mut journal = Journal::with_knobs(knobs);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add_with_words(ALICE, &new_post(topic), &[carol], "members only");
    journal.add_with_words(BOB, &comment(post), &[post], "quiet in here");
    journal
}

fn ids(entries: &[SignedEnvelope]) -> BTreeSet<Id> {
    entries.iter().map(|e| e.id).collect()
}

fn holds(store: &JournalStore) -> (BTreeSet<Id>, BTreeSet<Id>) {
    (ids(store.placed()), ids(store.waiting()))
}

/// Messages that carry or lead to journal data.
fn shares_data(message: &Message) -> bool {
    matches!(
        message,
        Message::Subscribed
            | Message::Reconcile { .. }
            | Message::Entries { .. }
            | Message::Bodies { .. }
            | Message::Announce { .. }
            | Message::Want { .. }
            | Message::Log { .. }
            | Message::Peers { .. }
    )
}

#[test]
fn two_members_sync_a_private_journal() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let half = all.len() / 2;
    let mut a = run_by(
        peer(&journal, &all[..half], &EVERYONE, &dir.path().join("a")),
        ALICE,
    );
    let mut b = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("b")), BOB);
    run(&mut a, &mut b, |_, _| {}).unwrap();
    assert_eq!(holds(&a.store), holds(&b.store));
    assert_eq!(a.store.view(), b.store.view());
}

#[test]
fn a_non_member_gets_nothing() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let mut erin = run_by(peer(&journal, &[], &EVERYONE, &dir.path().join("e")), ERIN);
    let mut bob = run_by(
        peer(
            &journal,
            &journal.entries[1..],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    let mut to_erin = Vec::new();
    run(&mut erin, &mut bob, |to, message| {
        if to == To::Opener {
            to_erin.push(message.clone());
        }
    })
    .unwrap();
    assert!(!to_erin.iter().any(shares_data), "{to_erin:?}");
    assert_eq!(to_erin.last(), Some(&Message::NoJournal));
    assert_eq!(
        erin.store.placed().len(),
        1,
        "only the genesis she started with"
    );
}

/// Erin holds a leaked copy and answers Alice. Alice checks Erin too, so
/// Alice shares nothing of her own.
#[test]
fn a_member_shares_nothing_with_a_non_member() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let half = &journal.entries[1..3];
    let mut alice = run_by(
        peer(
            &journal,
            &journal.entries[1..],
            &EVERYONE,
            &dir.path().join("a"),
        ),
        ALICE,
    );
    let mut erin = run_by(peer(&journal, half, &EVERYONE, &dir.path().join("e")), ERIN);
    let mut from_alice = Vec::new();
    run(&mut alice, &mut erin, |to, message| {
        if to == To::Answerer {
            from_alice.push(message.clone());
        }
    })
    .unwrap();
    assert!(!from_alice.iter().any(shares_data), "{from_alice:?}");
    assert_eq!(from_alice.last(), Some(&Message::NoJournal));
}

/// Mallory sits between Alice and Bob and passes Bob's challenge to Alice.
/// Alice's answer names her link with Mallory, so Bob refuses it.
#[test]
fn a_relayed_login_fails() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let mut alice = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("a")), ALICE);
    let mut bob = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("b")), BOB);
    let (alice_node, bob_node, mallory_node) = ([1u8; 32], [2u8; 32], [3u8; 32]);
    let hello = Message::Hello { versions: vec![1] };
    let subscribe = Message::Subscribe {
        journal: journal.id(),
    };

    let mut bob_side = Session::answer(nodes(bob_node, mallory_node));
    let from_bob = talk(&mut bob_side, &mut bob, vec![hello.clone(), subscribe]).unwrap();
    let Some(Message::Challenge { nonce }) = from_bob.last().cloned() else {
        panic!("bob should challenge: {from_bob:?}");
    };

    let (mut alice_side, _) = Session::open(journal.id(), nodes(alice_node, mallory_node));
    let from_alice = talk(
        &mut alice_side,
        &mut alice,
        vec![hello, Message::Challenge { nonce }],
    )
    .unwrap();
    let alices_answer = from_alice.last().cloned().unwrap();
    assert!(matches!(alices_answer, Message::Auth { .. }));

    let result = talk(&mut bob_side, &mut bob, vec![alices_answer]);
    assert!(
        matches!(result, Err(SessionError::Misbehaved(Misbehavior::Forged))),
        "{result:?}"
    );
}

/// Carol signs with a key her log never certified.
#[test]
fn an_uncertified_device_gets_nothing() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let mut carol = peer(&journal, &[], &EVERYONE, &dir.path().join("c"));
    carol.me = Some(Me {
        identity: CAROL.id(),
        device: SecretKey::from_bytes(&[77; 32]),
    });
    let mut bob = run_by(
        peer(
            &journal,
            &journal.entries[1..],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    let mut to_carol = Vec::new();
    run(&mut carol, &mut bob, |to, m| {
        if to == To::Opener {
            to_carol.push(m.clone());
        }
    })
    .unwrap();
    assert!(!to_carol.iter().any(shares_data));
}

/// Carol, logged in with one of these devices, on top of her usual log.
fn carol_with_device(
    journal: &Journal,
    dir: &std::path::Path,
    device: SecretKey,
    cert_kind: DeviceKind,
    expires: u64,
) -> Local {
    let mut cert = CAROL.cert(cert_kind, &[Action::Sync]);
    cert.device_pub = device.public_key();
    cert.expires = expires;
    let carol = peer(journal, &[], &EVERYONE, dir);
    carol
        .identity_store
        .add_many(&CAROL.log_plus(&[cert]))
        .unwrap();
    let mut carol = Local {
        identities: carol.identity_store.load_all().unwrap(),
        ..carol
    };
    carol.me = Some(Me {
        identity: CAROL.id(),
        device,
    });
    carol
}

#[test]
fn an_expired_device_gets_nothing_but_a_seed_gets_in() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];

    let old = SecretKey::from_bytes(&[61; 32]);
    // Fine when it was made, long expired by our clock now.
    let a_minute_later = TS + 60_000;
    let mut expired = carol_with_device(
        &journal,
        &dir.path().join("x"),
        old,
        DeviceKind::Seed,
        a_minute_later,
    );
    let mut bob = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("b1")), BOB);
    let mut to_carol = Vec::new();
    run(&mut expired, &mut bob, |to, m| {
        if to == To::Opener {
            to_carol.push(m.clone());
        }
    })
    .unwrap();
    assert!(!to_carol.iter().any(shares_data), "expired: {to_carol:?}");

    let seed = SecretKey::from_bytes(&[62; 32]);
    let mut seed_box = carol_with_device(
        &journal,
        &dir.path().join("s"),
        seed,
        DeviceKind::Seed,
        u64::MAX,
    );
    let mut bob = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("b2")), BOB);
    run(&mut seed_box, &mut bob, |_, _| {}).unwrap();
    assert_eq!(holds(&seed_box.store), holds(&bob.store), "the seed synced");
}

/// Dave just joined: Bob has never seen his admit. Dave brings it.
#[test]
fn a_new_member_brings_his_admit() {
    let mut journal = private_forum();
    let topic = journal.entries[1].id;
    let invite = journal.add(ALICE, &new_invite(2, 1), &[topic]);
    let admit = journal.add(DAVE, &admit_with(journal.id(), invite, 2, DAVE), &[invite]);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let mut dave = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("d")), DAVE);
    let mut bob = run_by(
        peer(
            &journal,
            &all[..all.len() - 1],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    run(&mut dave, &mut bob, |_, _| {}).unwrap();
    assert!(bob.store.placed().iter().any(|e| e.id == admit));
    assert_eq!(holds(&dave.store), holds(&bob.store));
}

/// Log in to Bob as Erin by hand, carrying this admit.
fn erin_logs_in_with(
    journal: &Journal,
    admit: &SignedEnvelope,
) -> Result<Vec<Message>, SessionError> {
    let dir = tempfile::tempdir().unwrap();
    let mut bob = run_by(
        peer(journal, &journal.entries[1..], &EVERYONE, dir.path()),
        BOB,
    );
    let mut session = Session::answer(nodes(ANSWERER_NODE, OPENER_NODE));
    let hello = Message::Hello { versions: vec![1] };
    let subscribe = Message::Subscribe {
        journal: journal.id(),
    };
    let out = talk(&mut session, &mut bob, vec![hello, subscribe])?;
    let Some(Message::Challenge { nonce }) = out.last().cloned() else {
        panic!("bob should challenge: {out:?}");
    };
    let mine = [8u8; 32];
    let device = ERIN.device(0);
    let id = journal.id();
    let sig = device.sign_challenge(&Challenge {
        journal: &id,
        their_nonce: &nonce,
        own_nonce: &mine,
        their_node: &ANSWERER_NODE,
        own_node: &OPENER_NODE,
    });
    let auth = Message::Auth {
        nonce: mine,
        device: device.public_key(),
        sig,
        identity: ERIN.id(),
        log: ERIN.log().iter().map(|e| e.to_bytes()).collect(),
        admit: Some(admit.to_bytes()),
    };
    talk(&mut session, &mut bob, vec![auth])
}

#[test]
fn a_refused_admit_ends_the_login_and_a_wrong_one_is_misbehavior() {
    let mut journal = private_forum();
    let topic = journal.entries[1].id;
    let invite = journal.add(ALICE, &new_invite(2, 1), &[topic]);
    // Made with the wrong invite secret: it fails like any synced entry.
    journal.add(ERIN, &admit_with(journal.id(), invite, 3, ERIN), &[invite]);
    let forged = journal.entries.pop().unwrap();
    let result = erin_logs_in_with(&journal, &forged);
    // Refused like a revoked invite: the session ends, but it's no strike.
    assert!(
        matches!(result, Err(SessionError::AdmitRefused)),
        "{result:?}"
    );
    // Someone else's admit is no good either.
    let carols = journal.entries[3].clone();
    assert_eq!(carols.envelope.entry_type, "member.admit");
    let result = erin_logs_in_with(&journal, &carols);
    assert!(
        matches!(result, Err(SessionError::Misbehaved(Misbehavior::BadAdmit))),
        "{result:?}"
    );
}

/// Carol logs in to Bob, then brings in her own removal. Bob stops.
#[test]
fn a_member_removed_mid_session_is_cut_off() {
    let mut journal = private_forum();
    let last = journal.entries.last().unwrap().id;
    let revoke = journal.add(ALICE, &revoke_member(CAROL, false), &[last]);
    let dir = tempfile::tempdir().unwrap();
    let all = &journal.entries[1..];
    let mut carol = run_by(peer(&journal, all, &EVERYONE, &dir.path().join("c")), CAROL);
    let mut bob = run_by(
        peer(
            &journal,
            &all[..all.len() - 1],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    let mut to_carol = Vec::new();
    run(&mut carol, &mut bob, |to, m| {
        if to == To::Opener {
            to_carol.push(m.clone());
        }
    })
    .unwrap();
    assert!(bob.store.placed().iter().any(|e| e.id == revoke));
    assert_eq!(to_carol.last(), Some(&Message::NoJournal), "{to_carol:?}");
}

/// A fake peer says "subscribed" without ever logging in. Alice must not
/// start syncing, or she would announce what she has.
#[test]
fn subscribed_without_a_login_is_refused() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let mut alice = run_by(
        peer(&journal, &journal.entries[1..], &EVERYONE, dir.path()),
        ALICE,
    );
    let (mut session, _) = Session::open(journal.id(), nodes(OPENER_NODE, ANSWERER_NODE));
    let hello = Message::Hello { versions: vec![1] };
    let result = talk(&mut session, &mut alice, vec![hello, Message::Subscribed]);
    assert!(
        matches!(
            result,
            Err(SessionError::Misbehaved(Misbehavior::OutOfOrder))
        ),
        "{result:?}"
    );
}

/// Carol's device was revoked in her own log. Her log still has the cert,
/// but a revoked device can't log in.
#[test]
fn a_revoked_device_gets_nothing() {
    let journal = private_forum();
    let dir = tempfile::tempdir().unwrap();
    let revoke = IdentityFacts::DeviceRevoke {
        cert: CAROL.cert_id(0),
        cut: Vec::new(),
    };
    let carol = peer(&journal, &[], &EVERYONE, &dir.path().join("c"));
    carol
        .identity_store
        .add_many(&CAROL.log_then(&[revoke]))
        .unwrap();
    let mut carol = run_by(carol, CAROL);
    let mut bob = run_by(
        peer(
            &journal,
            &journal.entries[1..],
            &EVERYONE,
            &dir.path().join("b"),
        ),
        BOB,
    );
    let mut to_carol = Vec::new();
    run(&mut carol, &mut bob, |to, m| {
        if to == To::Opener {
            to_carol.push(m.clone());
        }
    })
    .unwrap();
    assert!(!to_carol.iter().any(shares_data), "{to_carol:?}");
}
