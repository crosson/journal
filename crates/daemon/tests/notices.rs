// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Notifications, worked out from the journal (SPEC §12.1).

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::identity::shuffled;
use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};
use journal_daemon::mutes::Muted;
use journal_daemon::notices::{NotifyLevel, notices};
use journal_store::JournalStore;

const NOW: u64 = TS + 1_000_000;

fn store_from(journal: &Journal, entries: &[SignedEnvelope], dir: &Path) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let none = BTreeSet::new();
    let mut store = JournalStore::create(
        &dir.join("journal"),
        genesis,
        body,
        &journal.identities,
        &none,
    )
    .unwrap();
    let bodies: Vec<Vec<u8>> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|hash| journal.bodies[&hash].clone())
        .collect();
    store
        .add_batch(entries, &bodies, &journal.identities)
        .unwrap();
    store
}

fn id_list(ids: &[Id]) -> Value {
    Value::Array(
        ids.iter()
            .map(|id| Value::Bytes(id.to_bytes().to_vec()))
            .collect(),
    )
}

/// What happened in the journal, for Alice to hear about.
struct Story {
    journal: Journal,
    alice_post: Id,
    reply: Id,
    bob_post: Id,
    quote: Id,
    mention: Id,
    hide: Id,
    joined: Id,
    on_watched: Id,
}

fn story() -> Story {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let alice_post = journal.add(ALICE, &new_post(topic), &[topic]);
    let reply = journal.add(BOB, &comment(alice_post), &[alice_post]);
    let bob_post = journal.add(BOB, &new_post(topic), &[reply]);
    let alice_says = journal.add(ALICE, &comment(bob_post), &[bob_post]);
    let quoting = Value::Map(vec![
        (Value::Uint(0), Value::Text("agreed".into())),
        (Value::Uint(1), id_list(&[alice_says])),
    ]);
    let quote = journal.add_with_content(BOB, &comment(bob_post), &[alice_says], quoting);
    let mentioning = Value::Map(vec![
        (Value::Uint(0), Value::Text("Ask Alice".into())),
        (Value::Uint(1), Value::Text("she knows".into())),
        (Value::Uint(2), id_list(&[ALICE.id()])),
    ]);
    let mention = journal.add_with_content(BOB, &new_post(topic), &[quote], mentioning);
    let hide = journal.add(BOB, &hide(alice_post, true), &[mention]);
    let invite = journal.add(ALICE, &new_invite(1, 1), &[hide]);
    let joined = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let on_watched = journal.add(CAROL, &comment(bob_post), &[joined]);
    // A mod action on someone else's words is none of Alice's business.
    let carol_says = journal.add(CAROL, &comment(bob_post), &[on_watched]);
    journal.add(BOB, &common::journal::hide(carol_says, true), &[carol_says]);
    Story {
        journal,
        alice_post,
        reply,
        bob_post,
        quote,
        mention,
        hide,
        joined,
        on_watched,
    }
}

fn kinds(found: &[journal_daemon::notices::Notice]) -> Vec<(Id, &'static str)> {
    let mut list: Vec<(Id, &'static str)> = found.iter().map(|n| (n.id, n.kind)).collect();
    list.sort();
    list
}

fn sorted(mut list: Vec<(Id, &'static str)>) -> Vec<(Id, &'static str)> {
    list.sort();
    list
}

#[test]
fn alice_hears_what_concerns_her() {
    let story = story();
    let dir = tempfile::tempdir().unwrap();
    let store = store_from(&story.journal, &story.journal.entries[1..], dir.path());
    let none = BTreeSet::new();
    let found = notices(
        &store,
        &ALICE.id(),
        &none,
        NotifyLevel::RepliesAndMentions,
        &Muted::default(),
        NOW,
    );
    let want = sorted(vec![
        (story.reply, "reply"),
        (story.quote, "quote"),
        (story.mention, "mention"),
        (story.hide, "mod"),
        (story.joined, "joined"),
    ]);
    assert_eq!(kinds(&found), want);
    let hide = found.iter().find(|n| n.id == story.hide).unwrap();
    assert_eq!(
        (hide.action, hide.post),
        (Some("hide"), Some(story.alice_post))
    );
    assert!(hide.reason.is_some(), "no silent moderation");
    let reply = found.iter().find(|n| n.id == story.reply).unwrap();
    assert_eq!((reply.who, reply.post), (BOB.id(), Some(story.alice_post)));
}

#[test]
fn watching_a_post_brings_its_comments() {
    let story = story();
    let dir = tempfile::tempdir().unwrap();
    let store = store_from(&story.journal, &story.journal.entries[1..], dir.path());
    let watched = BTreeSet::from([story.bob_post]);
    let found = notices(
        &store,
        &ALICE.id(),
        &watched,
        NotifyLevel::RepliesAndMentions,
        &Muted::default(),
        NOW,
    );
    let seen = found.iter().find(|n| n.id == story.on_watched).unwrap();
    assert_eq!(seen.kind, "watched");
}

#[test]
fn the_level_sets_how_much_you_hear() {
    let story = story();
    let dir = tempfile::tempdir().unwrap();
    let store = store_from(&story.journal, &story.journal.entries[1..], dir.path());
    let none = BTreeSet::new();
    let quiet = notices(
        &store,
        &ALICE.id(),
        &none,
        NotifyLevel::None,
        &Muted::default(),
        NOW,
    );
    assert!(quiet.is_empty());
    let all = notices(
        &store,
        &ALICE.id(),
        &none,
        NotifyLevel::All,
        &Muted::default(),
        NOW,
    );
    let on_bob = all.iter().find(|n| n.id == story.on_watched).unwrap();
    assert_eq!(on_bob.kind, "activity");
    assert!(all.iter().all(|n| n.who != ALICE.id()), "never your own");
}

#[test]
fn notices_are_the_same_in_any_arrival_order() {
    let story = story();
    let dir = tempfile::tempdir().unwrap();
    let none = BTreeSet::new();
    let first = store_from(
        &story.journal,
        &story.journal.entries[1..],
        &dir.path().join("a"),
    );
    let want = notices(
        &first,
        &ALICE.id(),
        &none,
        NotifyLevel::All,
        &Muted::default(),
        NOW,
    );
    for seed in 0..4 {
        let order = shuffled(&story.journal.entries[1..], seed);
        let store = store_from(&story.journal, &order, &dir.path().join(format!("s{seed}")));
        let got = notices(
            &store,
            &ALICE.id(),
            &none,
            NotifyLevel::All,
            &Muted::default(),
            NOW,
        );
        assert_eq!(got, want, "seed {seed}");
    }
}

#[test]
fn nothing_from_people_you_muted_or_posts_you_hid() {
    let story = story();
    let dir = tempfile::tempdir().unwrap();
    let store = store_from(&story.journal, &story.journal.entries[1..], dir.path());
    let none = BTreeSet::new();
    let level = NotifyLevel::All;
    let all = notices(&store, &ALICE.id(), &none, level, &Muted::default(), NOW);
    assert!(all.iter().any(|n| n.who == BOB.id()));
    assert!(all.iter().any(|n| n.post == Some(story.alice_post)));

    let no_bob = Muted {
        people: BTreeSet::from([BOB.id()]),
        posts: BTreeSet::new(),
    };
    let found = notices(&store, &ALICE.id(), &none, level, &no_bob, NOW);
    assert!(found.iter().all(|n| n.who != BOB.id()));
    assert!(found.len() < all.len());

    let no_post = Muted {
        people: BTreeSet::new(),
        posts: BTreeSet::from([story.alice_post]),
    };
    let found = notices(&store, &ALICE.id(), &none, level, &no_post, NOW);
    assert!(found.iter().all(|n| n.post != Some(story.alice_post)));
}

#[test]
fn mods_hear_of_proofs_against_a_device() {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let key = CAROL.key();
    let first = journal.add_with_key(CAROL, &key, &new_post(topic), &[carol]);
    let words = Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".into())),
        (Value::Uint(1), Value::Text("body".into())),
    ]);
    let bad = journal.add_with_content(BOB, &new_post(topic), &[first], words);
    let one = journal.add_custom(CAROL, &key, &new_post(topic), &[first], 1, Some(first));
    let two = journal.add_custom(CAROL, &key, &comment(first), &[first], 1, Some(first));
    let dir = tempfile::tempdir().unwrap();
    let store = store_from(&journal, &journal.entries[1..], dir.path());
    let none = BTreeSet::new();
    let hear = |who: Id| {
        notices(
            &store,
            &who,
            &none,
            NotifyLevel::RepliesAndMentions,
            &Muted::default(),
            NOW,
        )
    };
    let found = hear(ALICE.id());
    let first_of_fork = one.min(two);
    assert_eq!(
        kinds(&found),
        sorted(vec![
            (bad, "bad-post"),
            (first_of_fork, "stolen-key"),
            (carol, "joined")
        ])
    );
    let proof = found.iter().find(|n| n.id == bad).unwrap();
    assert_eq!(proof.who, BOB.id());
    assert!(proof.problem.is_some(), "says what is wrong");
    let carols = hear(CAROL.id());
    assert!(
        carols
            .iter()
            .all(|n| n.kind != "bad-post" && n.kind != "stolen-key")
    );
}
