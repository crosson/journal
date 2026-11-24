//! Topics, and the Classic forum template (SPEC §6.8).

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, ReasonCode};
use journal_core::registry::{post_words_key, topic_words_key};

use crate::error::DaemonError;
use crate::read;
use crate::write::{Writer, write_as};

const RULES_TITLE: &str = "Rules";
const RULES_TEXT: &str = "1. Be kind.\n2. Stay on topic.\n3. No spam.\n\n\
Admins: edit this post to write your own rules.";

/// A new topic, after the others in the list.
pub fn create_topic(
    writer: &mut Writer<'_>,
    title: &str,
    description: &str,
    rights: PostRights,
) -> Result<Id, DaemonError> {
    let order = read::topics(writer.store)?.len();
    let words = Value::Map(vec![
        text(topic_words_key::TITLE, title),
        text(topic_words_key::DESCRIPTION, description),
        (
            Value::Uint(topic_words_key::ORDER),
            Value::Uint(u64::try_from(order).unwrap_or(u64::MAX)),
        ),
    ]);
    let facts = JournalFacts::TopicCreate {
        post_rights: rights,
    };
    write_as(writer, &facts, Some(words))
}

/// The Classic forum: an Admin topic only mods post in, with a pinned and
/// locked Rules post, and a General topic.
pub fn classic_template(writer: &mut Writer<'_>) -> Result<(), DaemonError> {
    let admin = create_topic(
        writer,
        "Admin",
        "News and rules from the admins.",
        PostRights::Mods,
    )?;
    create_topic(
        writer,
        "General",
        "Talk about anything.",
        PostRights::Members,
    )?;
    let words = Value::Map(vec![
        text(post_words_key::TITLE, RULES_TITLE),
        text(post_words_key::BODY, RULES_TEXT),
    ]);
    let rules = write_as(
        writer,
        &JournalFacts::PostCreate { topic: admin },
        Some(words),
    )?;
    let pin = JournalFacts::ModPin {
        post: rules,
        position: Some(1),
        reason: Some(ReasonCode::Rules),
    };
    write_as(writer, &pin, None)?;
    let lock = JournalFacts::ModLock {
        post: rules,
        locked: true,
        reason: Some(ReasonCode::Rules),
    };
    write_as(writer, &lock, None)?;
    Ok(())
}

fn text(key: u64, words: &str) -> (Value, Value) {
    (Value::Uint(key), Value::Text(words.to_string()))
}
