// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Deleted and pruned words are really gone from disk (SPEC §9.5, §9.6):
//! not just hidden from reads, but absent from every file in the
//! journal's folder.

use std::fs;
use std::path::Path;

use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, ReasonCode};
use journal_core::registry::topic_words_key;
use journal_core::{Id, Seed};
use journal_daemon::journals::{self, OpenJournal, folder_for};
use journal_daemon::write::write_entry;
use journal_daemon::{Home, content};

fn journal_with_topic(dir: &Path) -> (Home, OpenJournal, Id) {
    let home = Home::at(dir.to_path_buf());
    home.make_folders().unwrap();
    let mut open = journals::create(&home, &Seed::from_bytes([7; 32]), "Test", false).unwrap();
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
    (home, open, topic)
}

/// Every file under `folder` whose bytes contain `word`. Close the journal
/// first: Windows will not let anyone read a locked journal file.
fn files_with(folder: &Path, word: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut todo = vec![folder.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for item in fs::read_dir(&dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                todo.push(path);
            } else if contains(&fs::read(&path).unwrap(), word.as_bytes()) {
                found.push(path.display().to_string());
            }
        }
    }
    found
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Lots of words, so SQLite has to write real pages, not just one row.
fn long_text(word: &str) -> String {
    format!("{word} ").repeat(200)
}

#[test]
fn a_deleted_post_leaves_no_words_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (home, mut open, topic) = journal_with_topic(dir.path());
    let folder = folder_for(&home, &open.store.id());
    let words = long_text("zebraquokka");
    let title = "Titlewordmarmoset";
    let post = content::post(&mut open.writer(), &topic, title, &words, &[]).unwrap();
    content::comment(
        &mut open.writer(),
        &post,
        &long_text("Commentwordokapi"),
        &[],
        &[],
    )
    .unwrap();
    drop(open);
    assert!(
        !files_with(&folder, "zebraquokka").is_empty(),
        "the scan finds live words"
    );

    let mut open = journals::open(&home, "Test").unwrap();
    content::delete(&mut open.writer(), &post).unwrap();
    drop(open);
    assert_eq!(
        files_with(&folder, "zebraquokka"),
        Vec::<String>::new(),
        "post words"
    );
    assert_eq!(
        files_with(&folder, title),
        Vec::<String>::new(),
        "post title"
    );
}

#[test]
fn a_pruned_comment_leaves_no_words_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (home, mut open, topic) = journal_with_topic(dir.path());
    let folder = folder_for(&home, &open.store.id());
    let post = content::post(&mut open.writer(), &topic, "Hi", "hello", &[]).unwrap();
    let words = long_text("pangolinword");
    let comment = content::comment(&mut open.writer(), &post, &words, &[], &[]).unwrap();
    let prune = JournalFacts::ModPrune {
        target: comment,
        reason: ReasonCode::Spam,
    };
    write_entry(&mut open, &prune, None).unwrap();
    drop(open);
    // The author keeps a copy as proof (SPEC §9.5), here in `kept/`. That
    // is the only place: not the index, not the body store.
    let found = files_with(&folder, "pangolinword");
    assert_eq!(found.len(), 1, "{found:?}");
    let in_kept = Path::new(&found[0])
        .components()
        .any(|c| c.as_os_str() == "kept");
    assert!(in_kept, "{found:?}");
}
