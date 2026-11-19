// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

// Core's journal builder makes real, valid journals for these tests.
#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use common::identity::shuffled;
use common::journal::*;
use journal_core::journal::{PostRights, view_journal};
use journal_core::{Id, SignedEnvelope};
use journal_store::{Index, JournalStore};
use rusqlite::types::Value as SqlValue;

const TABLES: [&str; 6] = [
    "topics", "posts", "comments", "members", "mod_log", "search",
];

/// Alice makes a topic, Carol joins and posts, Bob replies.
/// Returns (journal, post, reply).
fn forum() -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    let post = journal.add_with_words(CAROL, &new_post(topic), &[carol], "my quad build");
    let reply = journal.add_with_words(BOB, &comment(post), &[post], "great frame");
    journal.add(ALICE, &star(post, true), &[reply]);
    (journal, post, reply)
}

fn folder(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("journal")
}

fn body_for(journal: &Journal, entry: &SignedEnvelope) -> Option<Vec<u8>> {
    entry
        .envelope
        .body_hash
        .and_then(|hash| journal.bodies.get(&hash).cloned())
}

fn give(store: &mut JournalStore, journal: &Journal, entry: &SignedEnvelope) {
    store.add_entry(entry, &journal.identities).unwrap();
    if let Some(body) = body_for(journal, entry) {
        store.add_body(&body, &journal.identities).unwrap();
    }
}

fn store_in_order(
    journal: &Journal,
    dir: &tempfile::TempDir,
    rest: &[SignedEnvelope],
) -> JournalStore {
    let genesis = &journal.entries[0];
    let body = body_for(journal, genesis).unwrap();
    let nobody = BTreeSet::new();
    let mut store =
        JournalStore::create(&folder(dir), genesis, &body, &journal.identities, &nobody).unwrap();
    for entry in rest {
        give(&mut store, journal, entry);
    }
    store
}

fn store_with_all(journal: &Journal, dir: &tempfile::TempDir) -> JournalStore {
    store_in_order(journal, dir, &journal.entries[1..])
}

/// Every row of every table, as text, in a fixed order.
fn dump(index: &Index) -> Vec<String> {
    let conn = index.connection();
    let mut out = Vec::new();
    for table in TABLES {
        let mut query = conn
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
            .unwrap();
        let columns = query.column_count();
        let rows = query
            .query_map([], |row| {
                let values: Vec<SqlValue> = (0..columns).map(|i| row.get(i).unwrap()).collect();
                Ok(format!("{table}: {values:?}"))
            })
            .unwrap();
        out.extend(rows.map(|row| row.unwrap()));
    }
    out
}

fn post_status(index: &Index, post: Id) -> (String, String) {
    index
        .connection()
        .query_row(
            "SELECT status, title FROM posts WHERE id = ?1",
            [post.to_bytes().to_vec()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

#[test]
fn deleting_the_index_and_rebuilding_gives_the_same_index() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    let before = dump(store.index());
    assert!(before.len() > 6, "the index has rows");
    drop(store);

    fs::remove_file(folder(&dir).join("index.sqlite")).unwrap();
    let nobody = BTreeSet::new();
    let store =
        JournalStore::open(&folder(&dir), &journal.id(), &journal.identities, &nobody).unwrap();
    assert_eq!(dump(store.index()), before);
}

#[test]
fn the_index_matches_a_fresh_build() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);

    let other = tempfile::tempdir().unwrap();
    let mut fresh = Index::create(&other.path().join("index.sqlite")).unwrap();
    let state = journal.build();
    fresh
        .fill(&view_journal(&state, &journal.entries, &journal.bodies))
        .unwrap();
    assert_eq!(dump(store.index()), dump(&fresh));
}

#[test]
fn any_arrival_order_gives_the_same_index() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let want = dump(store_with_all(&journal, &dir).index());
    for seed in 0..10 {
        let dir = tempfile::tempdir().unwrap();
        let order = shuffled(&journal.entries[1..], seed);
        let store = store_in_order(&journal, &dir, &order);
        assert_eq!(dump(store.index()), want, "seed {seed}");
    }
}

#[test]
fn search_finds_posts_and_comments() {
    let (journal, post, reply) = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    assert_eq!(store.index().search("quad build").unwrap(), vec![post]);
    assert_eq!(store.index().search("frame").unwrap(), vec![reply]);
    assert!(store.index().search("nothing here").unwrap().is_empty());
}

#[test]
fn a_delete_removes_the_search_entry() {
    let (mut journal, post, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let mut store = store_with_all(&journal, &dir);
    assert_eq!(store.index().search("quad").unwrap(), vec![post]);

    let gone = journal.add(CAROL, &delete(post), &[post]);
    give(
        &mut store,
        &journal,
        journal.entries.iter().find(|e| e.id == gone).unwrap(),
    );
    assert!(store.index().search("quad").unwrap().is_empty());
    assert_eq!(
        post_status(store.index(), post),
        ("deleted".into(), "".into())
    );
}

#[test]
fn a_prune_removes_the_search_entry() {
    let (mut journal, post, _) = forum();
    journal.add(ALICE, &prune(post), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    assert!(store.index().search("quad").unwrap().is_empty());
    assert_eq!(
        post_status(store.index(), post),
        ("pruned".into(), "".into())
    );
}

#[test]
fn hidden_posts_stay_out_of_search_but_keep_their_title() {
    let (mut journal, post, _) = forum();
    journal.add(ALICE, &hide(post, true), &[post]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    assert!(store.index().search("quad").unwrap().is_empty());
    assert_eq!(
        post_status(store.index(), post),
        ("hidden".into(), "A post".into())
    );
}

#[test]
fn search_text_is_never_read_as_a_query() {
    let (journal, _, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    for text in [
        "quad OR frame",
        "\"",
        "quad*",
        "NEAR(a b)",
        "title:quad",
        "-",
        "",
    ] {
        assert!(store.index().search(text).is_ok(), "{text:?}");
    }
    assert!(store.index().search("quad OR frame").unwrap().is_empty());
}

#[test]
fn rows_hold_the_right_values() {
    let (journal, post, _) = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_all(&journal, &dir);
    let (comments, stars, status): (i64, i64, String) = store
        .index()
        .connection()
        .query_row(
            "SELECT comments, stars, status FROM posts WHERE id = ?1",
            [post.to_bytes().to_vec()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((comments, stars, status.as_str()), (1, 1, "shown"));
    let members: i64 = store
        .index()
        .connection()
        .query_row("SELECT count(*) FROM members", [], |row| row.get(0))
        .unwrap();
    assert_eq!(members, 3, "Alice, Bob, and Carol");
}
