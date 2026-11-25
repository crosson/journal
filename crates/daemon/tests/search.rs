// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Search as the app sees it: matches with their post, topic, and author.

use journal_core::Seed;
use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, ReasonCode};
use journal_core::registry::topic_words_key;
use journal_daemon::read;
use journal_daemon::write::write_at;
use journal_daemon::{Home, content, journals, moderate};
use journal_store::SearchOrder;

#[test]
fn search_finds_posts_and_comments_with_their_place() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let mut open = journals::create(&home, &Seed::from_bytes([5; 32]), "Club", false).unwrap();
    let words = Value::Map(vec![
        (
            Value::Uint(topic_words_key::TITLE),
            Value::Text("Help".into()),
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
    let topic = write_at(&mut open.writer(), &facts, Some(words), Some(1_000)).unwrap();
    let post = content::post(
        &mut open.writer(),
        &topic,
        "Wiring help",
        "Which wire is ground?",
        &[],
    )
    .unwrap();
    // A different claimed time, so newest-first has an order to show.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let reply = content::comment(&mut open.writer(), &post, "The black wire.", &[], &[]).unwrap();
    let page = read::search(&open.store, "wire", SearchOrder::Newest, 0, u64::MAX).unwrap();
    let ids: Vec<_> = page.results.iter().map(|r| r.id).collect();
    assert_eq!(ids, [reply, post], "newest first");
    let comment = &page.results[0];
    assert!(comment.is_comment);
    assert_eq!((comment.post, comment.topic), (post, topic));
    assert_eq!(comment.title, "Wiring help");
    assert_eq!(comment.author, open.me.id);
    assert!(!page.more);

    // Hiding the post keeps its title out of a comment's result.
    moderate::hide(&mut open.writer(), &post, ReasonCode::Spam).unwrap();
    let page = read::search(&open.store, "black", SearchOrder::Best, 0, u64::MAX).unwrap();
    assert_eq!(page.results[0].id, reply);
    assert_eq!(page.results[0].title, "");
    let gone = read::search(&open.store, "ground", SearchOrder::Best, 0, u64::MAX).unwrap();
    assert!(
        gone.results.is_empty(),
        "the hidden post's own words aren't found"
    );
}
