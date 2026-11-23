//! Topics, and the Classic forum template (SPEC §6.8).

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, ReasonCode};
use journal_core::registry::{post_words_key, topic_words_key};

use crate::error::CliError;
use journal_daemon::journals::OpenJournal;
use journal_daemon::write::write_entry;

const RULES_TITLE: &str = "Rules";
const RULES_TEXT: &str = "1. Be kind.\n2. Stay on topic.\n3. No spam.\n\n\
Admins: edit this post to write your own rules.";

/// A topic as listed.
pub struct TopicRow {
    pub id: Id,
    pub title: String,
    pub post_rights: String,
    pub archived: bool,
}

pub fn create_topic(
    open: &mut OpenJournal,
    title: &str,
    description: &str,
    rights: PostRights,
) -> Result<Id, CliError> {
    let order = list_topics(open)?.len();
    let words = Value::Map(vec![
        (
            Value::Uint(topic_words_key::TITLE),
            Value::Text(title.to_string()),
        ),
        (
            Value::Uint(topic_words_key::DESCRIPTION),
            Value::Text(description.to_string()),
        ),
        (
            Value::Uint(topic_words_key::ORDER),
            Value::Uint(u64::try_from(order).unwrap_or(u64::MAX)),
        ),
    ]);
    let facts = JournalFacts::TopicCreate {
        post_rights: rights,
    };
    Ok(write_entry(open, &facts, Some(words))?)
}

/// Topics from the index, in the journal's order.
pub fn list_topics(open: &OpenJournal) -> Result<Vec<TopicRow>, CliError> {
    let conn = open.store.index().connection();
    let mut query = conn
        .prepare("SELECT id, title, post_rights, archived FROM topics ORDER BY ord, title, id")
        .map_err(journal_store::StoreError::from)?;
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })
        .map_err(journal_store::StoreError::from)?;
    let mut topics = Vec::new();
    for row in rows {
        let (id, title, post_rights, archived) = row.map_err(journal_store::StoreError::from)?;
        if let Ok(id) = Id::from_bytes(&id) {
            topics.push(TopicRow {
                id,
                title,
                post_rights,
                archived,
            });
        }
    }
    Ok(topics)
}

/// An Admin topic only mods post in, with a pinned, locked Rules post, and
/// a General topic for everyone.
pub fn classic_template(open: &mut OpenJournal) -> Result<(), CliError> {
    let admin = create_topic(
        open,
        "Admin",
        "News and rules from the admins.",
        PostRights::Mods,
    )?;
    create_topic(open, "General", "Talk about anything.", PostRights::Members)?;
    let words = Value::Map(vec![
        (
            Value::Uint(post_words_key::TITLE),
            Value::Text(RULES_TITLE.to_string()),
        ),
        (
            Value::Uint(post_words_key::BODY),
            Value::Text(RULES_TEXT.to_string()),
        ),
    ]);
    let rules = write_entry(
        open,
        &JournalFacts::PostCreate { topic: admin },
        Some(words),
    )?;
    let pin = JournalFacts::ModPin {
        post: rules,
        position: Some(1),
        reason: Some(ReasonCode::Rules),
    };
    write_entry(open, &pin, None)?;
    let lock = JournalFacts::ModLock {
        post: rules,
        locked: true,
        reason: Some(ReasonCode::Rules),
    };
    write_entry(open, &lock, None)?;
    Ok(())
}
