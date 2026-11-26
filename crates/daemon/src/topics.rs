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

/// What to change in a topic. `None` leaves that part as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TopicChange {
    pub title: Option<String>,
    pub description: Option<String>,
    pub order: Option<u16>,
    pub post_rights: Option<PostRights>,
    /// An archived topic takes no new posts; its posts still take comments.
    pub archived: Option<bool>,
}

pub fn update_topic(
    writer: &mut Writer<'_>,
    topic: &Id,
    change: &TopicChange,
) -> Result<Id, DaemonError> {
    let mut words = Vec::new();
    if let Some(title) = &change.title {
        words.push(text(topic_words_key::TITLE, title));
    }
    if let Some(description) = &change.description {
        words.push(text(topic_words_key::DESCRIPTION, description));
    }
    if let Some(order) = change.order {
        words.push((
            Value::Uint(topic_words_key::ORDER),
            Value::Uint(u64::from(order)),
        ));
    }
    let facts = JournalFacts::TopicUpdate {
        topic: *topic,
        post_rights: change.post_rights,
        archived: change.archived,
    };
    let no_facts = change.post_rights.is_none() && change.archived.is_none();
    if words.is_empty() && no_facts {
        return Err(DaemonError::NothingToChange);
    }
    let words = (!words.is_empty()).then_some(Value::Map(words));
    write_as(writer, &facts, words)
}

/// Move a topic one place up or down. Every topic gets its place in the
/// list as its order, so ties from older journals sort themselves out.
pub fn move_topic(writer: &mut Writer<'_>, topic: &Id, up: bool) -> Result<(), DaemonError> {
    let mut list: Vec<(Id, u16)> = read::topics(writer.store)?
        .into_iter()
        .map(|t| (t.id, t.order))
        .collect();
    let at = list
        .iter()
        .position(|(id, _)| id == topic)
        .ok_or(DaemonError::NoSuchTopic)?;
    let other = match up {
        true => at.checked_sub(1),
        false => Some(at + 1).filter(|n| *n < list.len()),
    };
    let Some(other) = other else {
        return Ok(());
    };
    list.swap(at, other);
    for (place, (id, order)) in list.iter().enumerate() {
        let place = u16::try_from(place).unwrap_or(u16::MAX);
        if *order != place {
            let change = TopicChange {
                order: Some(place),
                ..TopicChange::default()
            };
            update_topic(writer, id, &change)?;
        }
    }
    Ok(())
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
