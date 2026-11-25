// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The write calls the app uses: post, comment, quote, edit, delete, star.

use journal_core::cbor::Value;
use journal_core::journal::ReasonCode;
use journal_core::journal::{JournalFacts, PostRights, Status};
use journal_core::registry::topic_words_key;
use journal_core::{Id, Seed};
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::mutes::Muted;
use journal_daemon::write::{write_entry, writer_for};
use journal_daemon::{DaemonError, Home, content, moderate, read};
use journal_store::IdentityStore;
use journal_sync::activity::Activity;
use journal_sync::peers::KnownPeers;
use journal_sync::session::{Local, Me};

/// A new journal of your own with one topic. Keep the folder alive.
fn journal_with_topic() -> (tempfile::TempDir, OpenJournal, Id) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let mut open = journals::create(&home, &seed, "Test", false).unwrap();
    let words = Value::Map(vec![
        (
            Value::Uint(topic_words_key::TITLE),
            Value::Text("Talk".into()),
        ),
        (
            Value::Uint(topic_words_key::DESCRIPTION),
            Value::Text(String::new()),
        ),
        (Value::Uint(topic_words_key::ORDER), Value::Uint(0)),
    ]);
    let facts = JournalFacts::TopicCreate {
        post_rights: PostRights::Members,
    };
    let topic = write_entry(&mut open, &facts, Some(words)).unwrap();
    (dir, open, topic)
}

fn entry_count(open: &OpenJournal) -> usize {
    open.store.placed().len()
}

#[test]
fn a_post_and_a_comment_can_be_read_back() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "first *post*", &[]).unwrap();
    let reply = content::comment(&mut open.writer(), &post, "welcome", &[], &[]).unwrap();
    let detail = read::post(&open.store, &post).unwrap();
    assert_eq!(detail.item.title, "Hi");
    assert_eq!(detail.item.author, open.me.id);
    assert_eq!(detail.html.as_deref(), Some("<p>first <em>post</em></p>\n"));
    assert_eq!(detail.item.comments, 1);
    let page = read::comments(&open.store, &post, 0, u64::MAX).unwrap();
    assert_eq!(page.comments.len(), 1);
    assert_eq!(page.comments[0].id, reply);
    assert_eq!(page.comments[0].words.as_deref(), Some("welcome"));
}

#[test]
fn a_comment_can_quote_other_comments() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    let first = content::comment(&mut open.writer(), &post, "one", &[], &[]).unwrap();
    let second = content::comment(&mut open.writer(), &post, "two", &[], &[]).unwrap();
    let reply = content::comment(&mut open.writer(), &post, "both", &[first, second], &[]).unwrap();
    let quoted = open.store.viewer().comment(&reply).unwrap().quotes;
    assert_eq!(quoted, vec![first, second]);
}

#[test]
fn a_comment_can_quote_its_own_post() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    let reply = content::comment(&mut open.writer(), &post, "yes", &[post], &[]).unwrap();
    let quoted = open.store.viewer().comment(&reply).unwrap().quotes;
    assert_eq!(quoted, vec![post]);
}

#[test]
fn only_comments_and_the_own_post_can_be_quoted() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    let other = content::post(&mut open.writer(), &topic, "Other", "far", &[]).unwrap();
    let before = entry_count(&open);
    let unknown = Id::hash_of(b"nothing");
    for quote in [other, unknown] {
        let result = content::comment(&mut open.writer(), &post, "x", &[quote], &[]);
        assert!(matches!(result, Err(DaemonError::NotAComment)));
    }
    assert_eq!(entry_count(&open), before, "nothing was written");
}

#[test]
fn edits_change_the_words_and_title() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "old", &[]).unwrap();
    content::edit(&mut open.writer(), &post, Some("Hello"), "new", &[]).unwrap();
    let detail = read::post(&open.store, &post).unwrap();
    assert_eq!(detail.item.title, "Hello");
    assert_eq!(detail.words.as_deref(), Some("new"));
    content::edit(&mut open.writer(), &post, None, "newer", &[]).unwrap();
    let detail = read::post(&open.store, &post).unwrap();
    assert_eq!(detail.item.title, "Hello", "no title keeps the old one");
    assert_eq!(detail.words.as_deref(), Some("newer"));
}

#[test]
fn a_comment_edit_may_not_have_a_title() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    let reply = content::comment(&mut open.writer(), &post, "one", &[], &[]).unwrap();
    let before = entry_count(&open);
    let result = content::edit(&mut open.writer(), &reply, Some("Title"), "two", &[]);
    assert!(matches!(result, Err(DaemonError::Refused(_))), "{result:?}");
    assert_eq!(entry_count(&open), before, "nothing went in");
    content::edit(&mut open.writer(), &reply, None, "two", &[]).unwrap();
}

#[test]
fn deleting_a_post_takes_it_off_the_list() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    content::delete(&mut open.writer(), &post).unwrap();
    let detail = read::post(&open.store, &post).unwrap();
    assert_eq!(detail.item.note.unwrap().status, Status::Deleted);
    assert_eq!(detail.words, None);
    let list = read::posts(
        &open.store,
        Some(&topic),
        read::Sort::NewestPost,
        0,
        &Muted::default(),
        u64::MAX,
    );
    assert!(list.unwrap().posts.is_empty());
}

#[test]
fn stars_go_on_and_off() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    content::star(&mut open.writer(), &post, true).unwrap();
    assert_eq!(read::post(&open.store, &post).unwrap().item.stars, 1);
    content::star(&mut open.writer(), &post, false).unwrap();
    assert_eq!(read::post(&open.store, &post).unwrap().item.stars, 0);
}

#[test]
fn writing_to_a_missing_post_fails() {
    let (_dir, mut open, _topic) = journal_with_topic();
    let nowhere = Id::hash_of(b"nothing");
    assert!(content::comment(&mut open.writer(), &nowhere, "x", &[], &[]).is_err());
    assert!(content::star(&mut open.writer(), &nowhere, true).is_err());
    assert!(content::delete(&mut open.writer(), &nowhere).is_err());
}

#[test]
fn the_app_can_fetch_what_a_comment_quotes() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "words", &[]).unwrap();
    let first = content::comment(&mut open.writer(), &post, "one", &[], &[]).unwrap();
    let reply = content::comment(&mut open.writer(), &post, "yes", &[first], &[]).unwrap();
    let page = read::comments(&open.store, &post, 0, u64::MAX).unwrap();
    let listed = page.comments.iter().find(|c| c.id == reply).unwrap();
    assert_eq!(listed.quotes, vec![first]);
    let quoted = read::comment(&open.store, &first).unwrap().unwrap();
    assert_eq!(quoted.words.as_deref(), Some("one"));
    content::delete(&mut open.writer(), &first).unwrap();
    let gone = read::comment(&open.store, &first).unwrap().unwrap();
    assert_eq!(gone.words, None, "a deleted quote shows as deleted");
    assert_eq!(gone.note.unwrap().status, Status::Deleted);
    assert_eq!(read::comment(&open.store, &post).unwrap(), None);
}

/// The journal as sync holds it, with or without your identity.
fn as_local(open: OpenJournal, dir: &std::path::Path, mine: bool) -> Local {
    let identity = open.me.id;
    let me = mine.then_some(Me {
        identity,
        device: open.me.device,
    });
    Local {
        store: open.store,
        identity_store: IdentityStore::open(&dir.join("identities")).unwrap(),
        identities: open.identities,
        me,
        peers: KnownPeers::new(),
        activity: Activity::default(),
    }
}

#[test]
fn the_app_can_write_to_a_journal_sync_holds() {
    let (dir, open, topic) = journal_with_topic();
    let mut local = as_local(open, dir.path(), true);
    let before = local.store.change_count();
    let post = content::post(&mut writer_for(&mut local).unwrap(), &topic, "Hi", "x", &[]).unwrap();
    assert_eq!(read::post(&local.store, &post).unwrap().item.title, "Hi");
    assert!(local.store.change_count() > before, "the app gets an alert");
}

#[test]
fn a_journal_without_your_identity_cannot_be_written() {
    let (dir, open, _topic) = journal_with_topic();
    let mut local = as_local(open, dir.path(), false);
    assert!(matches!(
        writer_for(&mut local),
        Err(DaemonError::NoIdentity)
    ));
}

#[test]
fn you_see_your_own_role_and_stars() {
    let (_dir, mut open, topic) = journal_with_topic();
    let me = open.me.id;
    let you = read::you(&open.store, &me);
    assert_eq!(
        (you.member, you.role, you.can_write),
        (true, Some("admin"), true)
    );
    let stranger = read::you(&open.store, &Id::hash_of(b"someone"));
    assert_eq!((stranger.member, stranger.role), (false, None));
    let post = content::post(&mut open.writer(), &topic, "Hi", "x", &[]).unwrap();
    assert!(!read::starred(&open.store, &post, &me));
    content::star(&mut open.writer(), &post, true).unwrap();
    assert!(read::starred(&open.store, &post, &me));
    let other = content::post(&mut open.writer(), &topic, "Two", "y", &[]).unwrap();
    let both = read::starred_among(&open.store, &[other, post], &me);
    assert_eq!(both, [false, true]);
}

#[test]
fn mods_hide_pin_and_lock_and_undo_it() {
    let (_dir, mut open, topic) = journal_with_topic();
    let post = content::post(&mut open.writer(), &topic, "Hi", "x", &[]).unwrap();
    let item = |open: &OpenJournal| read::post(&open.store, &post).unwrap().item;

    moderate::hide(&mut open.writer(), &post, ReasonCode::Spam).unwrap();
    let note = item(&open).note.unwrap();
    assert_eq!(
        (note.status, note.reason.as_deref()),
        (Status::Hidden, Some("spam"))
    );
    moderate::unhide(&mut open.writer(), &post).unwrap();
    assert_eq!(item(&open).note, None);

    moderate::pin(&mut open.writer(), &post, Some(ReasonCode::Rules)).unwrap();
    assert!(item(&open).pinned);
    moderate::pin(&mut open.writer(), &post, None).unwrap();
    assert!(!item(&open).pinned);

    moderate::lock(&mut open.writer(), &post, Some(ReasonCode::OffTopic)).unwrap();
    assert!(item(&open).locked);
    let blocked = content::comment(&mut open.writer(), &post, "late", &[], &[]);
    assert!(blocked.is_err(), "a locked post takes no comments");
    moderate::lock(&mut open.writer(), &post, None).unwrap();
    assert!(!item(&open).locked);
    content::comment(&mut open.writer(), &post, "now", &[], &[]).unwrap();
}

#[test]
fn mentions_are_written_and_read_back() {
    let (_dir, mut open, topic) = journal_with_topic();
    let (sam, jo) = (Id::hash_of(b"sam"), Id::hash_of(b"jo"));
    let text = "thanks @[1], ask @[2]";
    let post = content::post(&mut open.writer(), &topic, "Hi", text, &[sam, jo]).unwrap();
    let detail = read::post(&open.store, &post).unwrap();
    let ids: Vec<Id> = detail.mentions.iter().map(|m| m.id).collect();
    assert_eq!(ids, [sam, jo]);
    let html = detail.html.unwrap();
    assert!(
        html.contains(r#"<span class="mention" data-mention="2"></span>"#),
        "{html}"
    );
    assert_eq!(
        detail.words.as_deref(),
        Some(text),
        "words keep the placeholder"
    );

    let reply = content::comment(&mut open.writer(), &post, "@[1] yes", &[], &[jo]).unwrap();
    let page = read::comments(&open.store, &post, 0, u64::MAX).unwrap();
    assert_eq!(page.comments[0].id, reply);
    assert_eq!(page.comments[0].mentions[0].id, jo);

    content::edit(&mut open.writer(), &post, None, "only @[1] now", &[jo]).unwrap();
    let edited = read::post(&open.store, &post).unwrap();
    let ids: Vec<Id> = edited.mentions.iter().map(|m| m.id).collect();
    assert_eq!(ids, [jo], "the latest edit's list goes with its words");
}

#[test]
fn eleven_mentions_or_a_repeat_are_refused() {
    let (_dir, mut open, topic) = journal_with_topic();
    let eleven: Vec<Id> = (0..11u8).map(|n| Id::hash_of(&[n])).collect();
    let before = entry_count(&open);
    assert!(content::post(&mut open.writer(), &topic, "Hi", "x", &eleven).is_err());
    let twice = [eleven[0], eleven[0]];
    assert!(content::post(&mut open.writer(), &topic, "Hi", "x", &twice).is_err());
    assert_eq!(entry_count(&open), before, "nothing went in");
    let ok = content::post(&mut open.writer(), &topic, "Hi", "x", &eleven[..10]);
    assert!(ok.is_ok(), "and you can still write: {ok:?}");
}
