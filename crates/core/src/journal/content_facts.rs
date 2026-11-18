//! Facts for posts, comments, edits, stars, and deletes (SPEC §5, §13.3).

use crate::cbor::Value;
use crate::error::{EntryError, JournalError};
use crate::fields::{get_id, id_value, optional_bool};
use crate::id::Id;
use crate::registry::{
    comment_create_key, content_delete_key, content_edit_key, post_create_key, star_set_key,
};

pub fn read_post_topic(facts: &Value) -> Result<Id, JournalError> {
    Ok(get_id(facts, post_create_key::TOPIC)?)
}

pub fn read_comment_post(facts: &Value) -> Result<Id, JournalError> {
    Ok(get_id(facts, comment_create_key::POST)?)
}

pub fn read_edit_target(facts: &Value) -> Result<Id, JournalError> {
    Ok(get_id(facts, content_edit_key::TARGET)?)
}

pub fn read_delete_target(facts: &Value) -> Result<Id, JournalError> {
    Ok(get_id(facts, content_delete_key::TARGET)?)
}

pub fn read_star(facts: &Value) -> Result<(Id, bool), JournalError> {
    let post = get_id(facts, star_set_key::POST)?;
    let on = optional_bool(facts, star_set_key::ON)?
        .ok_or(EntryError::MissingField(star_set_key::ON))?;
    Ok((post, on))
}

/// A facts map with a single ID in it.
pub fn one_id_value(key: u64, id: &Id) -> Value {
    Value::Map(vec![(Value::Uint(key), id_value(id))])
}

pub fn star_value(post: &Id, on: bool) -> Value {
    Value::Map(vec![
        (Value::Uint(star_set_key::POST), id_value(post)),
        (Value::Uint(star_set_key::ON), Value::Bool(on)),
    ])
}
