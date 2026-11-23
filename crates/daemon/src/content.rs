//! Writing posts, comments, edits, deletes, and stars as you.

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::fields::id_value;
use journal_core::journal::JournalFacts;
use journal_core::registry::{comment_words_key, edit_words_key, post_words_key};

use crate::error::DaemonError;
use crate::journals::OpenJournal;
use crate::write::write_entry;

pub fn post(
    open: &mut OpenJournal,
    topic: &Id,
    title: &str,
    text: &str,
) -> Result<Id, DaemonError> {
    let words = Value::Map(vec![
        text_pair(post_words_key::TITLE, title),
        text_pair(post_words_key::BODY, text),
    ]);
    let facts = JournalFacts::PostCreate { topic: *topic };
    write_entry(open, &facts, Some(words))
}

/// A comment on a post. It may quote other comments by ID (SPEC §5).
pub fn comment(
    open: &mut OpenJournal,
    post: &Id,
    text: &str,
    quotes: &[Id],
) -> Result<Id, DaemonError> {
    check_quotes(open, quotes)?;
    let mut pairs = vec![text_pair(comment_words_key::BODY, text)];
    if !quotes.is_empty() {
        let ids = quotes.iter().map(id_value).collect();
        pairs.push((Value::Uint(comment_words_key::QUOTES), Value::Array(ids)));
    }
    let facts = JournalFacts::CommentCreate { post: *post };
    write_entry(open, &facts, Some(Value::Map(pairs)))
}

/// A new version of your post or comment. Only posts may change the title.
pub fn edit(
    open: &mut OpenJournal,
    target: &Id,
    title: Option<&str>,
    text: &str,
) -> Result<Id, DaemonError> {
    let mut pairs = vec![text_pair(edit_words_key::BODY, text)];
    if let Some(title) = title {
        pairs.push(text_pair(edit_words_key::TITLE, title));
    }
    let facts = JournalFacts::ContentEdit { target: *target };
    write_entry(open, &facts, Some(Value::Map(pairs)))
}

pub fn delete(open: &mut OpenJournal, target: &Id) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ContentDelete { target: *target };
    write_entry(open, &facts, None)
}

pub fn star(open: &mut OpenJournal, post: &Id, on: bool) -> Result<Id, DaemonError> {
    let facts = JournalFacts::StarSet { post: *post, on };
    write_entry(open, &facts, None)
}

/// Each quote must be a comment we have. The journal rules don't check
/// this, since quotes are words, so a typo would quote nothing.
fn check_quotes(open: &OpenJournal, quotes: &[Id]) -> Result<(), DaemonError> {
    let viewer = open.store.viewer();
    match quotes.iter().find(|id| viewer.comment(id).is_none()) {
        Some(_) => Err(DaemonError::NotAComment),
        None => Ok(()),
    }
}

fn text_pair(key: u64, text: &str) -> (Value, Value) {
    (Value::Uint(key), Value::Text(text.to_string()))
}
