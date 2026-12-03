//! Writing posts, comments, edits, deletes, and stars as you. Each call
//! takes a `Writer`: see `OpenJournal::writer` and `writer_for`.

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::fields::id_value;
use journal_core::journal::JournalFacts;
use journal_core::registry::{comment_words_key, edit_words_key, post_words_key};

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

pub fn post(
    writer: &mut Writer<'_>,
    topic: &Id,
    title: &str,
    text: &str,
    mentions: &[Id],
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::PostCreate { topic: *topic };
    write_as(writer, &facts, Some(post_words(title, text, mentions)))
}

/// A post's words, as its body holds them.
pub fn post_words(title: &str, text: &str, mentions: &[Id]) -> Value {
    let mut pairs = vec![
        text_pair(post_words_key::TITLE, title),
        text_pair(post_words_key::BODY, text),
    ];
    pairs.extend(mention_pair(post_words_key::MENTIONS, mentions));
    Value::Map(pairs)
}

/// A comment on a post. It may quote other comments, or this post, by ID
/// (SPEC §5), and mention people (SPEC §12.1).
pub fn comment(
    writer: &mut Writer<'_>,
    post: &Id,
    text: &str,
    quotes: &[Id],
    mentions: &[Id],
) -> Result<Id, DaemonError> {
    check_quotes(writer, post, quotes)?;
    let facts = JournalFacts::CommentCreate { post: *post };
    write_as(writer, &facts, Some(comment_words(text, quotes, mentions)))
}

/// A comment's words, as its body holds them.
pub fn comment_words(text: &str, quotes: &[Id], mentions: &[Id]) -> Value {
    let mut pairs = vec![text_pair(comment_words_key::BODY, text)];
    if !quotes.is_empty() {
        let ids = quotes.iter().map(id_value).collect();
        pairs.push((Value::Uint(comment_words_key::QUOTES), Value::Array(ids)));
    }
    pairs.extend(mention_pair(comment_words_key::MENTIONS, mentions));
    Value::Map(pairs)
}

/// A new version of your post or comment. Only posts may change the title.
pub fn edit(
    writer: &mut Writer<'_>,
    target: &Id,
    title: Option<&str>,
    text: &str,
    mentions: &[Id],
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ContentEdit { target: *target };
    write_as(writer, &facts, Some(edit_words(title, text, mentions)))
}

pub fn edit_words(title: Option<&str>, text: &str, mentions: &[Id]) -> Value {
    let mut pairs = vec![text_pair(edit_words_key::BODY, text)];
    if let Some(title) = title {
        pairs.push(text_pair(edit_words_key::TITLE, title));
    }
    pairs.extend(mention_pair(edit_words_key::MENTIONS, mentions));
    Value::Map(pairs)
}

/// Who the words mention, if anyone (SPEC §12.1). Core checks the count
/// and repeats.
fn mention_pair(key: u64, mentions: &[Id]) -> Option<(Value, Value)> {
    if mentions.is_empty() {
        return None;
    }
    let ids = mentions.iter().map(id_value).collect();
    Some((Value::Uint(key), Value::Array(ids)))
}

pub fn delete(writer: &mut Writer<'_>, target: &Id) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ContentDelete { target: *target };
    write_as(writer, &facts, None)
}

pub fn star(writer: &mut Writer<'_>, post: &Id, on: bool) -> Result<Id, DaemonError> {
    let facts = JournalFacts::StarSet { post: *post, on };
    write_as(writer, &facts, None)
}

/// Each quote must be a comment we have, or the post being commented on.
/// The journal rules don't check this, since quotes are words, so a typo
/// would quote nothing.
fn check_quotes(writer: &Writer<'_>, post: &Id, quotes: &[Id]) -> Result<(), DaemonError> {
    let viewer = writer.store.viewer();
    let quotable = |id: &Id| id == post || viewer.comment(id).is_some();
    match quotes.iter().find(|id| !quotable(id)) {
        Some(_) => Err(DaemonError::NotAComment),
        None => Ok(()),
    }
}

fn text_pair(key: u64, text: &str) -> (Value, Value) {
    (Value::Uint(key), Value::Text(text.to_string()))
}
