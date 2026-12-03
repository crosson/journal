// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Search as the app sees it: matches with their post, topic, and author.

use journal_core::Seed;
use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, ReasonCode};
use journal_core::registry::topic_words_key;
use journal_daemon::read;
use journal_daemon::write::{write_as, write_at};
use journal_daemon::{Home, content, journals, moderate, topics};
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

    // Hiding the post takes its replies out of sight too.
    moderate::hide(&mut open.writer(), &post, ReasonCode::Spam).unwrap();
    let page = read::search(&open.store, "black", SearchOrder::Best, 0, u64::MAX).unwrap();
    assert!(page.results.is_empty());
    let gone = read::search(&open.store, "ground", SearchOrder::Best, 0, u64::MAX).unwrap();
    assert!(
        gone.results.is_empty(),
        "the hidden post's own words aren't found"
    );

    // Unhiding brings the reply back.
    moderate::unhide(&mut open.writer(), &post).unwrap();
    let page = read::search(&open.store, "black", SearchOrder::Best, 0, u64::MAX).unwrap();
    assert_eq!(page.results[0].id, reply);
}

#[test]
fn replies_to_a_pruned_post_are_not_found_but_to_a_deleted_one_are() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let mut open = journals::create(&home, &Seed::from_bytes([5; 32]), "Club", false).unwrap();
    let rights = PostRights::Members;
    let topic = topics::create_topic(&mut open.writer(), "Help", "", rights).unwrap();
    let mut replies = Vec::new();
    let mut posts = Vec::new();
    for title in ["Pruned", "Deleted"] {
        let post = content::post(&mut open.writer(), &topic, title, "words", &[]).unwrap();
        let reply = content::comment(&mut open.writer(), &post, "black", &[], &[]).unwrap();
        posts.push(post);
        replies.push(reply);
    }
    let prune = JournalFacts::ModPrune {
        target: posts[0],
        reason: ReasonCode::Spam,
    };
    write_as(&mut open.writer(), &prune, None).unwrap();
    content::delete(&mut open.writer(), &posts[1]).unwrap();

    let page = read::search(&open.store, "black", SearchOrder::Best, 0, u64::MAX).unwrap();
    let ids: Vec<_> = page.results.iter().map(|r| r.id).collect();
    assert_eq!(ids, [replies[1]]);
    assert_eq!(page.results[0].title, "", "the deleted title stays off");
}

#[test]
fn a_comment_knows_its_page() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let mut open = journals::create(&home, &Seed::from_bytes([5; 32]), "Club", false).unwrap();
    let rights = PostRights::Members;
    let topic = topics::create_topic(&mut open.writer(), "Help", "", rights).unwrap();
    let post = content::post(&mut open.writer(), &topic, "Long", "words", &[]).unwrap();
    let other = content::post(&mut open.writer(), &topic, "Other", "words", &[]).unwrap();
    for n in 0..read::PAGE_SIZE + 5 {
        content::comment(&mut open.writer(), &post, &format!("c {n}"), &[], &[]).unwrap();
    }
    let now = u64::MAX;
    for start in [0, read::PAGE_SIZE] {
        let page = read::comments(&open.store, &post, start, now).unwrap();
        for item in page.comments {
            let found = read::comment_page_start(&open.store, &post, &item.id, now).unwrap();
            assert_eq!(found, Some(start));
            let wrong = read::comment_page_start(&open.store, &other, &item.id, now).unwrap();
            assert_eq!(wrong, None, "not on that post");
        }
    }
    let itself = read::comment_page_start(&open.store, &post, &post, now).unwrap();
    assert_eq!(itself, None);
}
