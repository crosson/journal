// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::journal::*;
use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::{
    JournalView, PostRights, PostView, ReasonCode, Role, Status, Viewer, view_journal,
};
use journal_core::registry::{comment_words_key, topic_words_key};

/// Alice makes a topic and Carol joins. Returns (journal, topic, Carol's admit).
fn forum(journal: Journal) -> (Journal, Id, Id) {
    let mut journal = journal;
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    let carol = journal.add(
        CAROL,
        &admit_with(journal.id(), invite, 1, CAROL),
        &[invite],
    );
    (journal, topic, carol)
}

fn view(journal: &Journal) -> JournalView {
    let state = assert_same_in_any_order(journal);
    view_journal(&state, &journal.entries, &journal.bodies)
}

fn post(view: &JournalView, id: Id) -> &PostView {
    view.posts.iter().find(|p| p.id == id).unwrap()
}

fn words(pairs: &[(u64, &str)]) -> Value {
    Value::Map(
        pairs
            .iter()
            .map(|(k, v)| (Value::Uint(*k), Value::Text(v.to_string())))
            .collect(),
    )
}

#[test]
fn a_post_shows_its_title_words_and_counts() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add_with_words(CAROL, &new_post(topic), &[carol], "five inch build");
    let reply = journal.add_with_words(BOB, &comment(p), &[p], "nice frame");
    journal.add(ALICE, &star(p, true), &[reply]);
    let view = view(&journal);

    let shown = post(&view, p);
    assert_eq!(shown.title, "A post");
    assert_eq!(shown.words, "five inch build");
    assert_eq!(shown.topic, topic);
    assert_eq!(shown.author, CAROL.id());
    assert_eq!((shown.comments, shown.stars), (1, 1));
    assert_eq!(shown.status, Status::Shown);
    assert_eq!(view.comments[0].words, "nice frame");
}

#[test]
fn the_latest_edit_wins() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let retitle = journal.add_with_content(
        CAROL,
        &edit(p),
        &[p],
        words(&[(0, "Better title"), (1, "first fix")]),
    );
    journal.add_with_words(CAROL, &edit(p), &[retitle], "second fix");
    let view = view(&journal);
    let shown = post(&view, p);
    assert_eq!(
        shown.title, "Better title",
        "kept from the edit that set it"
    );
    assert_eq!(shown.words, "second fix");
}

#[test]
fn pins_locks_and_moves_show() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let other = journal.add(ALICE, &new_topic(PostRights::Members), &[carol]);
    let p = journal.add(CAROL, &new_post(topic), &[other]);
    let pinned = journal.add(ALICE, &pin(p, Some(1)), &[p]);
    let locked = journal.add(ALICE, &lock(p, true), &[pinned]);
    journal.add(ALICE, &move_post(p, other), &[locked]);
    let view = view(&journal);
    let shown = post(&view, p);
    assert_eq!(shown.pin, Some(1));
    assert!(shown.locked);
    assert_eq!(shown.topic, other);
}

#[test]
fn each_status_shows() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let deleted = journal.add(CAROL, &new_post(topic), &[carol]);
    let pruned = journal.add(CAROL, &new_post(topic), &[deleted]);
    let hidden = journal.add(CAROL, &new_post(topic), &[pruned]);
    let shown = journal.add(CAROL, &new_post(topic), &[hidden]);
    journal.add(CAROL, &delete(deleted), &[shown]);
    journal.add(ALICE, &prune(pruned), &[shown]);
    journal.add(ALICE, &hide(hidden, true), &[shown]);
    let view = view(&journal);

    assert_eq!(post(&view, deleted).status, Status::Deleted);
    assert_eq!(post(&view, pruned).status, Status::Pruned);
    assert_eq!(post(&view, hidden).status, Status::Hidden);
    assert_eq!(post(&view, shown).status, Status::Shown);
    for gone in [deleted, pruned] {
        assert_eq!(post(&view, gone).title, "", "removed words leave the view");
        assert_eq!(post(&view, gone).words, "");
    }
    assert_eq!(
        post(&view, hidden).title,
        "A post",
        "hidden stays one click away"
    );
}

#[test]
fn held_posts_wait_for_a_mod() {
    let (mut journal, topic, carol) = forum(Journal::new());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let reply = journal.add(BOB, &comment(p), &[p]);
    let view_before = view(&journal);
    assert_eq!(post(&view_before, p).status, Status::Held);

    journal.add(BOB, &approve(p), &[reply]);
    let view_after = view(&journal);
    assert_eq!(post(&view_after, p).status, Status::Shown);
}

#[test]
fn only_shown_comments_count() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let rude = journal.add(BOB, &comment(p), &[p]);
    let kind = journal.add(ALICE, &comment(p), &[rude]);
    journal.add(ALICE, &hide(rude, true), &[kind]);
    let view = view(&journal);
    assert_eq!(post(&view, p).comments, 1);
}

#[test]
fn members_show_their_roles() {
    let (mut journal, _, carol) = forum(Journal::new());
    journal.add(ALICE, &grant_mod(DAVE), &[carol]);
    let view = view(&journal);
    let role_of = |who: Person| {
        view.members
            .iter()
            .find(|m| m.identity == who.id())
            .map(|m| (m.role, m.probation))
    };
    assert_eq!(role_of(ALICE), Some((Some(Role::Admin), false)));
    assert_eq!(
        role_of(CAROL),
        Some((None, true)),
        "new members start on probation"
    );
    assert_eq!(role_of(MALLORY), None);
}

#[test]
fn topics_show_their_latest_title() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    journal.add(ALICE, &update_topic(topic, None, None), &[carol]);
    let view = view(&journal);
    assert_eq!(view.topics.len(), 1);
    assert_eq!(view.topics[0].title, "Renamed");
    assert_eq!(
        view.topics[0].description, "words",
        "kept from when it was made"
    );
}

#[test]
fn mod_actions_are_logged_with_reasons() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let hidden = journal.add(ALICE, &hide(p, true), &[p]);
    journal.add(ALICE, &prune(p), &[hidden]);
    let view = view(&journal);
    let actions: Vec<(&str, Option<ReasonCode>)> =
        view.mod_log.iter().map(|a| (a.action, a.reason)).collect();
    assert_eq!(actions.len(), 2);
    assert!(actions.contains(&("mod.hide", Some(ReasonCode::OffTopic))));
    assert!(actions.contains(&("mod.prune", Some(ReasonCode::Spam))));
    assert!(
        view.mod_log
            .iter()
            .all(|a| a.who == ALICE.id() && a.target == Some(p))
    );
}

#[test]
fn the_mod_log_names_undo_actions() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let hidden = journal.add(ALICE, &hide(p, true), &[p]);
    let shown = journal.add(ALICE, &hide(p, false), &[hidden]);
    let pinned = journal.add(ALICE, &pin(p, Some(1)), &[shown]);
    let unpinned = journal.add(ALICE, &pin(p, None), &[pinned]);
    let locked = journal.add(ALICE, &lock(p, true), &[unpinned]);
    journal.add(ALICE, &lock(p, false), &[locked]);
    let view = view(&journal);
    let mut actions: Vec<&str> = view.mod_log.iter().map(|a| a.action).collect();
    actions.sort();
    assert_eq!(
        actions,
        vec![
            "mod.hide",
            "mod.lock",
            "mod.pin",
            "mod.unhide",
            "mod.unlock",
            "mod.unpin"
        ]
    );
}

#[test]
fn one_row_at_a_time_matches_the_full_view() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add_with_words(CAROL, &new_post(topic), &[carol], "first");
    let reply = journal.add_with_words(BOB, &comment(p), &[p], "nice");
    let hidden = journal.add(ALICE, &hide(reply, true), &[reply]);
    let state = assert_same_in_any_order(&journal);
    let full = view_journal(&state, &journal.entries, &journal.bodies);
    let by_id = journal.entries.iter().map(|e| (e.id, e.clone())).collect();
    let viewer = Viewer::new(&state, &by_id, &journal.bodies);

    assert_eq!(viewer.post(&p).as_ref(), Some(post(&full, p)));
    assert_eq!(viewer.comment(&reply).as_ref(), full.comments.first());
    assert_eq!(viewer.topic(&topic).as_ref(), full.topics.first());
    assert_eq!(viewer.mod_action(&hidden).as_ref(), full.mod_log.first());
    let carol_row = full.members.iter().find(|m| m.identity == CAROL.id());
    assert_eq!(viewer.member(&CAROL.id()).as_ref(), carol_row);

    assert_eq!(viewer.post(&reply), None);
    assert_eq!(viewer.comment(&p), None);
    assert_eq!(viewer.topic(&p), None);
    assert_eq!(viewer.mod_action(&p), None);
    assert_eq!(viewer.member(&p), None);
}

/// A comment's words with the comments it quotes.
fn quoting(text: &str, quotes: &[Id]) -> Value {
    let ids = quotes
        .iter()
        .map(|id| Value::Bytes(id.to_bytes().to_vec()))
        .collect();
    Value::Map(vec![
        (
            Value::Uint(comment_words_key::BODY),
            Value::Text(text.to_string()),
        ),
        (Value::Uint(comment_words_key::QUOTES), Value::Array(ids)),
    ])
}

#[test]
fn comments_keep_their_quotes_until_removed() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let p = journal.add(CAROL, &new_post(topic), &[carol]);
    let first = journal.add(BOB, &comment(p), &[p]);
    let reply = journal.add_with_content(CAROL, &comment(p), &[first], quoting("yes", &[first]));
    let edited = journal.add(CAROL, &edit(reply), &[reply]);
    let gone = journal.add_with_content(BOB, &comment(p), &[edited], quoting("no", &[reply]));
    journal.add(BOB, &delete(gone), &[gone]);
    let view = view(&journal);
    let quotes_of = |id: Id| {
        let found = view.comments.iter().find(|c| c.id == id).unwrap();
        found.quotes.clone()
    };
    assert_eq!(quotes_of(reply), vec![first], "an edit keeps the quotes");
    assert_eq!(quotes_of(first), Vec::<Id>::new());
    assert_eq!(quotes_of(gone), Vec::<Id>::new(), "deleted words are gone");
}

#[test]
fn topics_keep_their_latest_order() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    assert_eq!(view(&journal).topics[0].order, 1, "as made");
    let words = Value::Map(vec![(Value::Uint(topic_words_key::ORDER), Value::Uint(5))]);
    let moved = journal.add_with_content(ALICE, &update_topic(topic, None, None), &[carol], words);
    journal.add(ALICE, &update_topic(topic, None, None), &[moved]);
    let view = view(&journal);
    assert_eq!(view.topics[0].order, 5, "a rename keeps the order");
    assert_eq!(view.topics[0].title, "Renamed");
}

#[test]
fn each_person_sees_their_own_star() {
    let (mut journal, topic, carol) = forum(Journal::new());
    let p = journal.add(ALICE, &new_post(topic), &[carol]);
    let bob_on = journal.add(BOB, &star(p, true), &[p]);
    let bob_off = journal.add(BOB, &star(p, false), &[bob_on]);
    journal.add(CAROL, &star(p, true), &[bob_off]);
    let state = assert_same_in_any_order(&journal);
    let by_id = journal.entries.iter().map(|e| (e.id, e.clone())).collect();
    let viewer = Viewer::new(&state, &by_id, &journal.bodies);
    assert!(!viewer.starred(&p, &BOB.id()), "the latest star wins");
    assert!(!viewer.starred(&p, &ALICE.id()), "never starred");
    assert!(viewer.starred(&p, &CAROL.id()), "shown to her on probation");
    assert_eq!(viewer.post(&p).unwrap().stars, 0, "but not counted yet");
}

#[test]
fn mentions_are_read_from_the_words() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let ids = Value::Array(vec![
        Value::Bytes(BOB.id().to_bytes().to_vec()),
        Value::Bytes(CAROL.id().to_bytes().to_vec()),
    ]);
    let words = Value::Map(vec![
        (Value::Uint(0), Value::Text("Hi".into())),
        (Value::Uint(1), Value::Text("hey you two".into())),
        (Value::Uint(2), ids),
    ]);
    let p = journal.add_with_content(ALICE, &new_post(topic), &[carol], words);
    let plain = journal.add(ALICE, &new_post(topic), &[p]);
    let state = assert_same_in_any_order(&journal);
    let by_id = journal.entries.iter().map(|e| (e.id, e.clone())).collect();
    let viewer = Viewer::new(&state, &by_id, &journal.bodies);
    assert_eq!(viewer.mentions(&p), vec![BOB.id(), CAROL.id()]);
    assert_eq!(viewer.mentions(&plain), Vec::<Id>::new());
    assert_eq!(viewer.status(&p), Status::Shown);
    assert_eq!(viewer.shown_mentions(&p), vec![BOB.id(), CAROL.id()]);
}

#[test]
fn shown_mentions_follow_the_latest_edit() {
    let (mut journal, topic, carol) = forum(Journal::without_probation());
    let only_bob = Value::Array(vec![Value::Bytes(BOB.id().to_bytes().to_vec())]);
    let p = journal.add(ALICE, &new_post(topic), &[carol]);
    let words = Value::Map(vec![
        (Value::Uint(1), Value::Text("ask @[1]".into())),
        (Value::Uint(2), only_bob),
    ]);
    journal.add_with_content(ALICE, &edit(p), &[p], words);
    let state = assert_same_in_any_order(&journal);
    let by_id = journal.entries.iter().map(|e| (e.id, e.clone())).collect();
    let viewer = Viewer::new(&state, &by_id, &journal.bodies);
    assert_eq!(
        viewer.mentions(&p),
        Vec::<Id>::new(),
        "the original had none"
    );
    assert_eq!(viewer.shown_mentions(&p), vec![BOB.id()]);
}
