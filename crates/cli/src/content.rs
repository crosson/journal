//! Posts, comments, edits, deletes, and stars.

use std::io::Read;

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::JournalFacts;
use journal_core::registry::{comment_words_key, edit_words_key, post_words_key};

use crate::error::CliError;
use crate::topics::list_topics;
use journal_daemon::hex::digest_hex;
use journal_daemon::journals::OpenJournal;
use journal_daemon::write::write_entry;

pub fn post(open: &mut OpenJournal, topic: &str, title: &str, text: &str) -> Result<Id, CliError> {
    let topic = find_topic(open, topic)?;
    let words = words(&[(post_words_key::TITLE, title), (post_words_key::BODY, text)]);
    Ok(write_entry(
        open,
        &JournalFacts::PostCreate { topic },
        Some(words),
    )?)
}

pub fn comment(open: &mut OpenJournal, post: &str, text: &str) -> Result<Id, CliError> {
    let post = find_entry(open, post)?;
    let words = words(&[(comment_words_key::BODY, text)]);
    Ok(write_entry(
        open,
        &JournalFacts::CommentCreate { post },
        Some(words),
    )?)
}

/// A new version of your post or comment. Only posts may change the title.
pub fn edit(
    open: &mut OpenJournal,
    target: &str,
    title: Option<&str>,
    text: &str,
) -> Result<Id, CliError> {
    let target = find_entry(open, target)?;
    let mut pairs = vec![(edit_words_key::BODY, text)];
    if let Some(title) = title {
        pairs.push((edit_words_key::TITLE, title));
    }
    Ok(write_entry(
        open,
        &JournalFacts::ContentEdit { target },
        Some(words(&pairs)),
    )?)
}

pub fn delete(open: &mut OpenJournal, target: &str) -> Result<Id, CliError> {
    let target = find_entry(open, target)?;
    Ok(write_entry(
        open,
        &JournalFacts::ContentDelete { target },
        None,
    )?)
}

pub fn star(open: &mut OpenJournal, post: &str, on: bool) -> Result<Id, CliError> {
    let post = find_entry(open, post)?;
    Ok(write_entry(
        open,
        &JournalFacts::StarSet { post, on },
        None,
    )?)
}

/// The text given with `--text`, or else everything piped in.
pub fn text_or_input(text: Option<String>, input: &mut impl Read) -> Result<String, CliError> {
    if let Some(text) = text {
        return Ok(text);
    }
    let mut piped = String::new();
    input.read_to_string(&mut piped)?;
    Ok(piped.trim_end_matches('\n').to_string())
}

/// A topic by exact title, or by the start of its ID.
pub fn find_topic(open: &OpenJournal, which: &str) -> Result<Id, CliError> {
    let topics = list_topics(open)?;
    let by_title: Vec<Id> = topics
        .iter()
        .filter(|t| t.title == which)
        .map(|t| t.id)
        .collect();
    let ids: Vec<Id> = topics.iter().map(|t| t.id).collect();
    let found = if by_title.is_empty() {
        by_prefix(&ids, which)
    } else {
        by_title
    };
    one(found, which)
}

/// Any accepted entry by the start of its ID (4+ hex digits).
pub fn find_entry(open: &OpenJournal, which: &str) -> Result<Id, CliError> {
    let ids: Vec<Id> = open.store.state().accepted.keys().copied().collect();
    one(by_prefix(&ids, which), which)
}

fn by_prefix(ids: &[Id], which: &str) -> Vec<Id> {
    if which.len() < 4 {
        return Vec::new();
    }
    ids.iter()
        .filter(|id| digest_hex(id).starts_with(which))
        .copied()
        .collect()
}

fn one(found: Vec<Id>, which: &str) -> Result<Id, CliError> {
    match found.as_slice() {
        [id] => Ok(*id),
        [] => Err(CliError::NotFound(which.to_string())),
        _ => Err(CliError::TooManyMatches(which.to_string())),
    }
}

fn words(pairs: &[(u64, &str)]) -> Value {
    Value::Map(
        pairs
            .iter()
            .map(|(key, text)| (Value::Uint(*key), Value::Text(text.to_string())))
            .collect(),
    )
}
