// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What waits for a mod: held posts and comments, and who is on probation.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::journal::*;
use journal_core::Id;
use journal_core::journal::PostRights;
use journal_daemon::read;
use journal_daemon::waiting::{Waiting, waiting};
use journal_store::JournalStore;

fn store_of(journal: &Journal, dir: &Path) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let mut store = JournalStore::create(
        &dir.join("journal"),
        genesis,
        body,
        &journal.identities,
        &BTreeSet::new(),
    )
    .unwrap();
    let entries = &journal.entries[1..];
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

/// Carol joins (bar 3, approval on), then posts and comments on Alice's post.
struct Forum {
    journal: Journal,
    welcome: Id,
    held_post: Id,
    held_comment: Id,
}

fn forum() -> Forum {
    let mut journal = Journal::with_knobs(knobs());
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let welcome = journal.add_with_words(ALICE, &new_post(topic), &[topic], "welcome");
    let invite = journal.add(ALICE, &new_invite(1, 1), &[welcome]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let held_post = journal.add_with_words(CAROL, &new_post(topic), &[carol], "my first quad");
    let held_comment = journal.add_with_words(CAROL, &comment(welcome), &[held_post], "thanks");
    Forum {
        journal,
        welcome,
        held_post,
        held_comment,
    }
}

fn ids(found: &Waiting) -> Vec<Id> {
    found.items.iter().map(|item| item.id).collect()
}

#[test]
fn held_posts_and_comments_wait_in_time_order() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let found = waiting(&store_of(&forum.journal, dir.path()));
    let mut want = vec![forum.held_post, forum.held_comment];
    want.sort();
    let mut got = ids(&found);
    got.sort();
    assert_eq!(got, want);
    assert!(!found.more);
    let order: Vec<(u64, Id)> = found.items.iter().map(|i| (i.time, i.id)).collect();
    assert!(order.is_sorted(), "oldest first, then by ID");

    let post = found
        .items
        .iter()
        .find(|i| i.id == forum.held_post)
        .unwrap();
    assert!(!post.is_comment);
    assert_eq!(post.post, forum.held_post);
    assert_eq!(post.author, CAROL.id());
    assert!(post.words.contains("my first quad"), "{}", post.words);

    let reply = found
        .items
        .iter()
        .find(|i| i.id == forum.held_comment)
        .unwrap();
    assert!(reply.is_comment);
    assert_eq!(reply.post, forum.welcome, "opens the post it is on");
    assert!(reply.words.contains("thanks"), "{}", reply.words);
}

#[test]
fn members_on_probation_show_how_far_along_they_are() {
    let mut forum = forum();
    let approved = forum
        .journal
        .add(ALICE, &approve(forum.held_post), &[forum.held_comment]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let page = read::person(&store, &CAROL.id());
    assert!(page.probation);
    assert_eq!((page.counted_posts, page.bar), (1, 3));
    let found = waiting(&store);
    assert_eq!(ids(&found), [forum.held_comment], "approved, so shown");
    let carol: Vec<_> = found.probation.iter().map(|m| m.id).collect();
    assert_eq!(carol, [CAROL.id()], "the admins never are");
    assert_eq!(
        (found.probation[0].counted_posts, found.probation[0].bar),
        (1, 3)
    );

    forum.journal.add(ALICE, &approve(CAROL.id()), &[approved]);
    let dir = tempfile::tempdir().unwrap();
    let found = waiting(&store_of(&forum.journal, dir.path()));
    assert!(found.probation.is_empty(), "let off probation");
    assert_eq!(
        ids(&found),
        [forum.held_comment],
        "letting her off doesn't approve what was held"
    );
}
