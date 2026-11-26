// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The read calls the app uses: lists, one post, comments, reveal.

#[path = "../../core/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::identity::shuffled;
use common::journal::*;
use journal_core::cbor::Value;
use journal_core::journal::{PostRights, Status};
use journal_core::registry::comment_words_key;
use journal_core::{Id, SignedEnvelope};
use journal_daemon::mutes::Muted;
use journal_daemon::read::{self, PAGE_SIZE, Sort, StarWindow};
use journal_store::JournalStore;

/// Far enough after the builder's fixed time that nothing is capped.
const NOW: u64 = TS + 1_000_000;

fn store_from(journal: &Journal, entries: &[SignedEnvelope], dir: &Path) -> JournalStore {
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

fn store_of(journal: &Journal, dir: &Path) -> JournalStore {
    store_from(journal, &journal.entries[1..], dir)
}

/// A topic with three posts by Alice: one plain, one hidden by Bob, one
/// deleted by Alice. The plain post has a shown and a hidden comment.
struct Forum {
    journal: Journal,
    topic: Id,
    plain: Id,
    hidden: Id,
    deleted: Id,
    reply: Id,
    hidden_reply: Id,
}

fn forum() -> Forum {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let plain = journal.add_with_words(ALICE, &new_post(topic), &[topic], "hello all");
    let hidden = journal.add_with_words(ALICE, &new_post(topic), &[plain], "rude words");
    let deleted = journal.add_with_words(ALICE, &new_post(topic), &[hidden], "oops");
    let reply = journal.add_with_words(BOB, &comment(plain), &[deleted], "hi back");
    let hidden_reply = journal.add_with_words(ALICE, &comment(plain), &[reply], "off topic");
    let hide_post = journal.add(BOB, &hide(hidden, true), &[hidden_reply]);
    let hide_reply = journal.add(BOB, &hide(hidden_reply, true), &[hide_post]);
    journal.add(ALICE, &delete(deleted), &[hide_reply]);
    Forum {
        journal,
        topic,
        plain,
        hidden,
        deleted,
        reply,
        hidden_reply,
    }
}

#[test]
fn lists_leave_out_deleted_posts_and_hide_hidden_titles() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let list = read::posts(
        &store,
        Some(&forum.topic),
        Sort::LatestActivity,
        0,
        &Muted::default(),
        NOW,
    )
    .unwrap();
    let ids: BTreeSet<Id> = list.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, BTreeSet::from([forum.plain, forum.hidden]));
    assert!(!ids.contains(&forum.deleted));
    let hidden = list.posts.iter().find(|p| p.id == forum.hidden).unwrap();
    assert_eq!(hidden.title, "");
    let note = hidden.note.as_ref().unwrap();
    assert_eq!(note.status, Status::Hidden);
    assert_eq!(note.by, Some(BOB.id()));
    assert_eq!(note.reason.as_deref(), Some("off_topic"));
    let plain = list.posts.iter().find(|p| p.id == forum.plain).unwrap();
    assert_eq!(
        (plain.title.as_str(), plain.note.is_none()),
        ("A post", true)
    );
}

#[test]
fn an_open_post_has_words_only_when_shown() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let plain = read::post(&store, &forum.plain).unwrap();
    assert_eq!(plain.words.as_deref(), Some("hello all"));
    assert_eq!(plain.html.as_deref(), Some("<p>hello all</p>\n"));
    let hidden = read::post(&store, &forum.hidden).unwrap();
    assert_eq!((hidden.words, hidden.html), (None, None));
    assert!(matches!(
        read::post(&store, &Id::hash_of(b"nothing")),
        Err(journal_daemon::DaemonError::NoSuchPost)
    ));
}

#[test]
fn hidden_comments_come_as_notes() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let page = read::comments(&store, &forum.plain, 0, NOW).unwrap();
    assert!(!page.more);
    let reply = page.comments.iter().find(|c| c.id == forum.reply).unwrap();
    assert_eq!(reply.words.as_deref(), Some("hi back"));
    assert_eq!(reply.html.as_deref(), Some("<p>hi back</p>\n"));
    let hidden = page
        .comments
        .iter()
        .find(|c| c.id == forum.hidden_reply)
        .unwrap();
    assert_eq!((&hidden.words, &hidden.html), (&None, &None));
    assert_eq!(hidden.note.as_ref().unwrap().status, Status::Hidden);
}

#[test]
fn reveal_gives_hidden_words_but_not_deleted_ones() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let post = read::reveal(&store, &forum.hidden).unwrap();
    assert_eq!(post.title.as_deref(), Some("A post"));
    assert_eq!(post.words, "rude words");
    assert_eq!(post.html, "<p>rude words</p>\n");
    let reply = read::reveal(&store, &forum.hidden_reply).unwrap();
    assert_eq!((reply.title, reply.words.as_str()), (None, "off topic"));
    assert_eq!(read::reveal(&store, &forum.deleted), None);
    assert_eq!(read::reveal(&store, &forum.plain), None);
}

#[test]
fn a_pruned_post_says_who_removed_it_and_reveals_nothing() {
    let mut forum = forum();
    let last = *forum.journal.entries.last().map(|e| &e.id).unwrap();
    forum.journal.add(ALICE, &prune(forum.plain), &[last]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let pruned = read::post(&store, &forum.plain).unwrap();
    let note = pruned.item.note.unwrap();
    assert_eq!(
        (note.status, note.by, note.reason.as_deref()),
        (Status::Pruned, Some(ALICE.id()), Some("spam"))
    );
    assert_eq!(pruned.words, None);
    assert_eq!(read::reveal(&store, &forum.plain), None);
}

/// A topic with `n` posts by Alice from one device, the first one pinned.
fn long_topic(n: usize) -> (Journal, Id, Id) {
    let mut journal = Journal::without_probation();
    let key = ALICE.device(0);
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    let mut first = None;
    for _ in 0..n {
        last = journal.add_with_key(ALICE, &key, &new_post(topic), &[last]);
        first.get_or_insert(last);
    }
    let first = first.unwrap();
    journal.add_with_key(ALICE, &key, &pin(first, Some(0)), &[last]);
    (journal, topic, first)
}

#[test]
fn pinned_posts_come_first_and_only_on_the_first_page() {
    let (journal, topic, pinned) = long_topic(PAGE_SIZE + 5);
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&journal, dir.path());
    let first = read::posts(
        &store,
        Some(&topic),
        Sort::LatestActivity,
        0,
        &Muted::default(),
        NOW,
    )
    .unwrap();
    assert_eq!(first.pinned.len(), 1);
    assert_eq!(first.pinned[0].id, pinned);
    assert!(first.pinned[0].pinned);
    assert_eq!(first.posts.len(), PAGE_SIZE);
    assert!(first.more);
    let second = read::posts(
        &store,
        Some(&topic),
        Sort::LatestActivity,
        PAGE_SIZE,
        &Muted::default(),
        NOW,
    )
    .unwrap();
    assert!(second.pinned.is_empty());
    assert_eq!(second.posts.len(), 4);
    assert!(!second.more);
    let mut all: BTreeSet<Id> = first.posts.iter().map(|p| p.id).collect();
    all.extend(second.posts.iter().map(|p| p.id));
    assert_eq!(all.len(), PAGE_SIZE + 4);
    assert!(!all.contains(&pinned));
}

#[test]
fn every_sort_lists_the_same_posts() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let sorts = [
        Sort::LatestActivity,
        Sort::NewestPost,
        Sort::MostComments,
        Sort::MostStars(StarWindow::AllTime),
        Sort::MostStars(StarWindow::Month),
        Sort::MostStars(StarWindow::Week),
    ];
    for sort in sorts {
        let list =
            read::posts(&store, Some(&forum.topic), sort, 0, &Muted::default(), NOW).unwrap();
        assert_eq!(list.posts.len(), 2, "{sort:?}");
    }
}

#[test]
fn reads_are_the_same_in_any_arrival_order() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, &dir.path().join("in_order"));
    let want = read::posts(
        &store,
        None,
        Sort::LatestActivity,
        0,
        &Muted::default(),
        NOW,
    )
    .unwrap();
    let want_comments = read::comments(&store, &forum.plain, 0, NOW).unwrap();
    for seed in 0..5 {
        let order = shuffled(&forum.journal.entries[1..], seed);
        let place = dir.path().join(format!("shuffled_{seed}"));
        let store = store_from(&forum.journal, &order, &place);
        let got = read::posts(
            &store,
            None,
            Sort::LatestActivity,
            0,
            &Muted::default(),
            NOW,
        )
        .unwrap();
        assert_eq!(got, want, "seed {seed}");
        let comments = read::comments(&store, &forum.plain, 0, NOW).unwrap();
        assert_eq!(comments, want_comments, "seed {seed}");
    }
}

#[test]
fn a_hidden_comment_shows_its_quotes_only_when_revealed() {
    let mut forum = forum();
    let last = *forum.journal.entries.last().map(|e| &e.id).unwrap();
    let words = Value::Map(vec![
        (
            Value::Uint(comment_words_key::BODY),
            Value::Text("me too".into()),
        ),
        (
            Value::Uint(comment_words_key::QUOTES),
            Value::Array(vec![Value::Bytes(forum.reply.to_bytes().to_vec())]),
        ),
    ]);
    let quoting = forum
        .journal
        .add_with_content(ALICE, &comment(forum.plain), &[last], words);
    forum.journal.add(BOB, &hide(quoting, true), &[quoting]);
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let listed = read::comment(&store, &quoting).unwrap().unwrap();
    assert_eq!(listed.quotes, Vec::<Id>::new());
    let revealed = read::reveal(&store, &quoting).unwrap();
    assert_eq!(revealed.quotes, vec![forum.reply]);
}

#[test]
fn read_results_go_out_as_plain_json() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let hex = |id: &Id| journal_daemon::hex::id_to_hex(id);
    let list = read::posts(
        &store,
        Some(&forum.topic),
        Sort::LatestActivity,
        0,
        &Muted::default(),
        NOW,
    )
    .unwrap();
    let json = serde_json::to_value(&list).unwrap();
    let hidden = json["posts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == hex(&forum.hidden).as_str())
        .unwrap();
    assert_eq!(hidden["topic"], hex(&forum.topic).as_str());
    assert_eq!(hidden["title"], "");
    let name = format!("~{}", journal_core::display::proquint_name(&ALICE.id()));
    assert_eq!(hidden["author_name"], name.as_str());
    let alice = journal_core::display::sigil(&ALICE.id());
    assert_eq!(hidden["author_sigil"]["color"], alice.color);
    let rows = hidden["author_sigil"]["cells"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (row, want) in rows.iter().zip(alice.cells) {
        let got: Vec<bool> = row
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_bool().unwrap())
            .collect();
        assert_eq!(got, want);
    }
    let bob = journal_core::display::sigil(&BOB.id());
    assert_eq!(hidden["note"]["by_sigil"]["color"], bob.color);
    assert_eq!(hidden["note"]["status"], "hidden");
    assert_eq!(hidden["note"]["by"], hex(&BOB.id()).as_str());
    let bob = format!("~{}", journal_core::display::proquint_name(&BOB.id()));
    assert_eq!(hidden["note"]["by_name"], bob.as_str());
    assert_eq!(hidden["note"]["reason"], "off_topic");
    let topics = serde_json::to_value(read::topics(&store).unwrap()).unwrap();
    assert_eq!(topics[0]["id"], hex(&forum.topic).as_str());
    assert_eq!(topics[0]["post_rights"], "members");
}

#[test]
fn a_person_page_shows_who_they_are_and_their_posts() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    let alice = read::person(&store, &ALICE.id());
    let short = journal_core::display::short_fingerprint(&ALICE.id());
    assert_eq!(alice.short_fingerprint, short);
    assert_eq!(
        alice.full_fingerprint.len(),
        64 + 15,
        "64 digits, 15 dashes"
    );
    assert_eq!((alice.member, alice.role), (true, Some("admin")));
    let posts = read::posts_by(&store, &ALICE.id(), 0, NOW).unwrap();
    let ids: BTreeSet<Id> = posts.posts.iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        BTreeSet::from([forum.plain, forum.hidden]),
        "not the deleted one"
    );
    let bob = read::posts_by(&store, &BOB.id(), 0, NOW).unwrap();
    assert!(bob.posts.is_empty(), "Bob only commented");
}

#[test]
fn a_reply_names_the_post_author_and_the_quoted_once() {
    let forum = forum();
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&forum.journal, dir.path());
    // As Carol: Alice wrote the post, Bob the reply, Alice the other one.
    let quotes = [forum.reply, forum.hidden_reply];
    let people = read::replied_to(&store, &forum.plain, &quotes, &CAROL.id());
    assert_eq!(people, [ALICE.id(), BOB.id()]);
    // As Alice, she is left out.
    let people = read::replied_to(&store, &forum.plain, &quotes, &ALICE.id());
    assert_eq!(people, [BOB.id()]);
}

/// Every post you'd see, page by page, following `next`.
fn every_page(store: &journal_store::JournalStore, topic: &Id, muted: &Muted) -> Vec<Id> {
    let mut seen = Vec::new();
    let mut start = 0;
    loop {
        let list = read::posts(store, Some(topic), Sort::NewestPost, start, muted, NOW).unwrap();
        assert!(list.posts.len() <= PAGE_SIZE);
        seen.extend(list.pinned.iter().chain(&list.posts).map(|p| p.id));
        if !list.more {
            return seen;
        }
        assert!(list.next > start, "paging moves on");
        start = list.next;
    }
}

#[test]
fn posts_you_hid_or_muted_are_left_out_and_paging_still_works() {
    let (journal, topic, pinned) = long_topic(PAGE_SIZE * 2 + 3);
    let dir = tempfile::tempdir().unwrap();
    let store = store_of(&journal, dir.path());
    let all = every_page(&store, &topic, &Muted::default());
    assert_eq!(all.len(), PAGE_SIZE * 2 + 3, "each post once");

    let hidden: std::collections::BTreeSet<Id> = all.iter().skip(1).step_by(2).copied().collect();
    let muted = Muted {
        people: Default::default(),
        posts: hidden.clone(),
    };
    let shown = every_page(&store, &topic, &muted);
    assert!(shown.iter().all(|id| !hidden.contains(id)));
    let mut want: Vec<Id> = all
        .iter()
        .filter(|id| !hidden.contains(id))
        .copied()
        .collect();
    want.sort();
    want.dedup();
    let mut got = shown.clone();
    got.sort();
    got.dedup();
    assert_eq!(got, want, "nothing else is lost between pages");

    let alice = Muted {
        people: [ALICE.id()].into(),
        posts: Default::default(),
    };
    assert!(every_page(&store, &topic, &alice).is_empty());
    assert!(all.contains(&pinned));
}
