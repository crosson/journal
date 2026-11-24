// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Searching shown posts and comments: every word, any order, the last as
//! a prefix, ranked, paged, with snippets.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::journal::*;
use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::PostRights;
use journal_store::{JournalStore, MATCH_END, MATCH_START, Page, SearchOrder};

fn post_words(title: &str, body: &str) -> Value {
    Value::Map(vec![
        (Value::Uint(0), Value::Text(title.into())),
        (Value::Uint(1), Value::Text(body.into())),
    ])
}

struct Found {
    _dir: tempfile::TempDir,
    store: JournalStore,
    batteries: Id,
    motors: Id,
    reply: Id,
    hidden: Id,
}

/// Two posts at different times, a comment, and a hidden post.
fn forum() -> Found {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let batteries = journal.add_with_content(
        ALICE,
        &new_post(topic),
        &[topic],
        post_words("Battery storage", "Keep packs at storage voltage."),
    );
    let motors = journal.add_with_content(
        BOB,
        &new_post(topic),
        &[batteries],
        post_words(
            "Motors run hot",
            "After two battery packs the motors are hot.",
        ),
    );
    let reply =
        journal.add_with_words(BOB, &comment(motors), &[motors], "Check the battery wires.");
    let hidden = journal.add_with_content(
        ALICE,
        &new_post(topic),
        &[reply],
        post_words("Battery spam", "buy batteries"),
    );
    journal.add(BOB, &hide(hidden, true), &[hidden]);
    let dir = tempfile::tempdir().unwrap();
    let genesis = &journal.entries[0];
    let body = &journal.bodies[&genesis.envelope.body_hash.unwrap()];
    let none = BTreeSet::new();
    let mut store = JournalStore::create(
        &dir.path().join("j"),
        genesis,
        body,
        &journal.identities,
        &none,
    )
    .unwrap();
    let rest = &journal.entries[1..];
    let bodies: Vec<Vec<u8>> = rest
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .map(|h| journal.bodies[&h].clone())
        .collect();
    store.add_batch(rest, &bodies, &journal.identities).unwrap();
    Found {
        _dir: dir,
        store,
        batteries,
        motors,
        reply,
        hidden,
    }
}

const ALL: Page = Page {
    skip: 0,
    count: 100,
};

fn ids(found: &Found, text: &str, order: SearchOrder) -> Vec<Id> {
    let rows = found
        .store
        .index()
        .search_rows(text, order, u64::MAX, ALL)
        .unwrap();
    rows.into_iter().map(|row| row.id).collect()
}

#[test]
fn every_word_must_be_there_in_any_order() {
    let found = forum();
    let set =
        |text: &str| -> BTreeSet<Id> { ids(&found, text, SearchOrder::Best).into_iter().collect() };
    assert_eq!(
        set("battery"),
        BTreeSet::from([found.batteries, found.motors, found.reply])
    );
    assert_eq!(set("hot motors"), BTreeSet::from([found.motors]));
    assert_eq!(set("motors battery"), BTreeSet::from([found.motors]));
    assert!(set("battery dragon").is_empty());
}

#[test]
fn the_last_word_can_be_unfinished() {
    let found = forum();
    let got: BTreeSet<Id> = ids(&found, "volt", SearchOrder::Best).into_iter().collect();
    assert_eq!(got, BTreeSet::from([found.batteries]));
    assert!(
        ids(&found, "volt packs", SearchOrder::Best).is_empty(),
        "only the last word"
    );
}

#[test]
fn hidden_words_are_never_found() {
    let found = forum();
    assert!(!ids(&found, "battery", SearchOrder::Best).contains(&found.hidden));
    assert!(ids(&found, "spam", SearchOrder::Best).is_empty());
}

#[test]
fn a_title_match_ranks_first_and_newest_sorts_by_time() {
    let found = forum();
    let best = ids(&found, "battery", SearchOrder::Best);
    assert_eq!(best[0], found.batteries, "the word is in its title");
    let newest = ids(&found, "battery", SearchOrder::Newest);
    assert_eq!(newest, by_time(&found, &newest));
}

/// These IDs, newest claimed time first, lower ID first on a tie.
fn by_time(found: &Found, list: &[Id]) -> Vec<Id> {
    let mut sorted = list.to_vec();
    let time = |id: &Id| found.store.envelope(id).unwrap().envelope.ts;
    sorted.sort_by(|a, b| time(b).cmp(&time(a)).then(a.cmp(b)));
    sorted
}

#[test]
fn snippets_mark_the_matches() {
    let found = forum();
    let rows = found
        .store
        .index()
        .search_rows("motors", SearchOrder::Best, u64::MAX, ALL)
        .unwrap();
    let snippet = &rows[0].snippet;
    assert!(
        snippet.contains(&format!("{MATCH_START}motors{MATCH_END}")),
        "{snippet:?}"
    );
    assert!(
        snippet.starts_with("After two"),
        "words, not the title: {snippet:?}"
    );
}

#[test]
fn results_come_in_pages() {
    let found = forum();
    let page = |skip| Page { skip, count: 2 };
    let index = found.store.index();
    let first = index
        .search_rows("battery", SearchOrder::Newest, u64::MAX, page(0))
        .unwrap();
    let second = index
        .search_rows("battery", SearchOrder::Newest, u64::MAX, page(2))
        .unwrap();
    assert_eq!((first.len(), second.len()), (2, 1));
    let all = ids(&found, "battery", SearchOrder::Newest);
    let paged: Vec<Id> = first.iter().chain(&second).map(|row| row.id).collect();
    assert_eq!(paged, all, "pages follow on with no gaps");
}

#[test]
fn typed_text_is_never_a_search_command() {
    let found = forum();
    for text in [
        "battery OR spam",
        "NEAR(battery motors)",
        "title:battery",
        "\"",
        "-",
        "*",
        "",
    ] {
        assert!(
            found
                .store
                .index()
                .search_rows(text, SearchOrder::Best, u64::MAX, ALL)
                .is_ok(),
            "{text:?}"
        );
    }
    assert!(
        ids(&found, "battery OR spam", SearchOrder::Best).is_empty(),
        "OR is just a word"
    );
}
