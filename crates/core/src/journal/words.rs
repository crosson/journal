//! Checking the words in each body (SPEC §8, §13.3).

use crate::body::Body;
use crate::cbor::Value;
use crate::error::{EntryError, JournalError};
use crate::fields::{get_id_list, optional_text, optional_uint};
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::{Parent, ParentKind};
use crate::limits::{
    MAX_DESCRIPTION_CHARS, MAX_ENTRY_BYTES, MAX_JOURNAL_NAME_CHARS, MAX_MENTIONS, MAX_NOTE_CHARS,
    MAX_POST_TITLE_CHARS, MAX_QUOTES, MAX_TOPIC_TITLE_CHARS,
};
use crate::registry::{
    comment_words_key, edit_words_key, journal_words_key, mod_words_key, post_words_key,
    topic_words_key,
};
use crate::text::{check_line, check_multiline};

/// Must the field be there?
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Required,
    Optional,
}

/// Check a body's words against the rules for its entry type.
/// Unknown word fields are ignored (SPEC §13.5).
pub fn check_journal_words(facts: &JournalFacts, body: &Body) -> Result<(), JournalError> {
    let words = &body.content;
    match facts {
        JournalFacts::Genesis { parent, .. } => {
            check_volume(words, parent.as_ref())?;
            check_name_words(words, Need::Required)
        }
        JournalFacts::Knobs(changes) => {
            let found = check_name_words(words, Need::Optional)?;
            nothing_changed(changes.is_empty() && !found)
        }
        JournalFacts::TopicCreate { .. } => check_topic_words(words, Need::Required),
        JournalFacts::TopicUpdate {
            post_rights,
            archived,
            ..
        } => {
            let found = check_topic_words(words, Need::Optional)?;
            nothing_changed(post_rights.is_none() && archived.is_none() && !found)
        }
        // These have no body; `read_journal_facts` refuses one.
        JournalFacts::InviteCreate { .. }
        | JournalFacts::MemberAdmit { .. }
        | JournalFacts::MemberLeave { .. }
        | JournalFacts::RoleGrant { .. }
        | JournalFacts::Archive { .. }
        | JournalFacts::Snapshot(_)
        | JournalFacts::QuorumPropose { .. }
        | JournalFacts::QuorumApprove { .. }
        | JournalFacts::QuorumCancel { .. }
        | JournalFacts::StarSet { .. }
        | JournalFacts::ContentDelete { .. } => Ok(false),
        JournalFacts::PostCreate { .. } => check_post_words(words),
        JournalFacts::CommentCreate { .. } => check_comment_words(words),
        JournalFacts::ContentEdit { .. } => check_edit_words(words),
        JournalFacts::ModApprove { .. }
        | JournalFacts::InviteRevoke { .. }
        | JournalFacts::MemberRevoke { .. }
        | JournalFacts::ModPin { .. }
        | JournalFacts::ModLock { .. }
        | JournalFacts::ModMove { .. }
        | JournalFacts::ModHide { .. }
        | JournalFacts::ModPrune { .. }
        | JournalFacts::RoleRevoke { .. } => {
            multiline(words, mod_words_key::NOTE, MAX_NOTE_CHARS, Need::Optional)
        }
    }
    .map(|_| ())
}

/// Does an edit change the title? Only edits of posts may (SPEC §13.3).
pub fn edit_has_title(body: &Body) -> bool {
    body.content.map_get(edit_words_key::TITLE).is_some()
}

fn check_post_words(words: &Value) -> Result<bool, JournalError> {
    line(
        words,
        post_words_key::TITLE,
        MAX_POST_TITLE_CHARS,
        Need::Required,
    )?;
    multiline(words, post_words_key::BODY, MAX_ENTRY_BYTES, Need::Required)?;
    id_list(words, post_words_key::MENTIONS, MAX_MENTIONS)
}

fn check_comment_words(words: &Value) -> Result<bool, JournalError> {
    multiline(
        words,
        comment_words_key::BODY,
        MAX_ENTRY_BYTES,
        Need::Required,
    )?;
    id_list(words, comment_words_key::QUOTES, MAX_QUOTES)?;
    id_list(words, comment_words_key::MENTIONS, MAX_MENTIONS)
}

fn check_edit_words(words: &Value) -> Result<bool, JournalError> {
    line(
        words,
        edit_words_key::TITLE,
        MAX_POST_TITLE_CHARS,
        Need::Optional,
    )?;
    multiline(words, edit_words_key::BODY, MAX_ENTRY_BYTES, Need::Required)?;
    id_list(words, edit_words_key::MENTIONS, MAX_MENTIONS)
}

/// An optional list of IDs: short, and no repeats.
fn id_list(words: &Value, key: u64, max: usize) -> Result<bool, JournalError> {
    if words.map_get(key).is_none() {
        return Ok(false);
    }
    let ids = get_id_list(words, key)?;
    let repeats = ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id));
    if ids.len() > max || repeats {
        return Err(JournalError::BadIdList(key));
    }
    Ok(true)
}

/// Journal name and description. Returns true if either was there.
fn check_name_words(words: &Value, need: Need) -> Result<bool, JournalError> {
    let name = line(words, journal_words_key::NAME, MAX_JOURNAL_NAME_CHARS, need)?;
    let description = multiline(
        words,
        journal_words_key::DESCRIPTION,
        MAX_DESCRIPTION_CHARS,
        need,
    )?;
    Ok(name || description)
}

/// A volume number is only on a successor, and is 2 or more (SPEC §7.2).
fn check_volume(words: &Value, parent: Option<&Parent>) -> Result<(), JournalError> {
    let Some(volume) = optional_uint(words, journal_words_key::VOLUME)? else {
        return Ok(());
    };
    let successor = parent.is_some_and(|p| p.kind == ParentKind::Successor);
    match successor && volume >= 2 {
        true => Ok(()),
        false => Err(JournalError::BadVolume),
    }
}

/// Topic title, description, and order. Returns true if any was there.
fn check_topic_words(words: &Value, need: Need) -> Result<bool, JournalError> {
    let title = line(words, topic_words_key::TITLE, MAX_TOPIC_TITLE_CHARS, need)?;
    let description = multiline(
        words,
        topic_words_key::DESCRIPTION,
        MAX_DESCRIPTION_CHARS,
        need,
    )?;
    let order = order(words, need)?;
    Ok(title || description || order)
}

fn line(words: &Value, key: u64, max: usize, need: Need) -> Result<bool, JournalError> {
    match text(words, key, need)? {
        Some(text) => check_line(text, max)
            .map(|()| true)
            .map_err(|problem| JournalError::BadText(key, problem)),
        None => Ok(false),
    }
}

fn multiline(words: &Value, key: u64, max: usize, need: Need) -> Result<bool, JournalError> {
    match text(words, key, need)? {
        Some(text) => check_multiline(text, max)
            .map(|()| true)
            .map_err(|problem| JournalError::BadText(key, problem)),
        None => Ok(false),
    }
}

fn text(words: &Value, key: u64, need: Need) -> Result<Option<&str>, JournalError> {
    match (optional_text(words, key)?, need) {
        (None, Need::Required) => Err(EntryError::MissingField(key).into()),
        (found, _) => Ok(found),
    }
}

/// Topic order is a u16 (SPEC §13.3).
fn order(words: &Value, need: Need) -> Result<bool, JournalError> {
    match (optional_uint(words, topic_words_key::ORDER)?, need) {
        (None, Need::Required) => Err(EntryError::MissingField(topic_words_key::ORDER).into()),
        (None, Need::Optional) => Ok(false),
        (Some(n), _) if n > u64::from(u16::MAX) => Err(JournalError::BadOrder),
        (Some(_), _) => Ok(true),
    }
}

fn nothing_changed(nothing: bool) -> Result<bool, JournalError> {
    match nothing {
        true => Err(JournalError::NothingChanged),
        false => Ok(true),
    }
}
