//! Genesis rules and the small types it uses (SPEC §7, §13.3).

use crate::cbor::Value;
use crate::envelope::Envelope;
use crate::error::{EntryError, JournalError};
use crate::fields::{get_id, get_id_list, get_text, id_value};
use crate::id::Id;
use crate::limits::{MAX_ADMINS, MAX_PARENTS};
use crate::registry::{genesis_key, parent_key};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentKind {
    Fork,
    Successor,
}

/// Where a fork or successor came from (SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parent {
    pub journal: Id,
    pub split: Vec<Id>,
    pub kind: ParentKind,
}

/// Who may start posts in a topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostRights {
    Members,
    Mods,
}

impl ParentKind {
    pub fn name(&self) -> &'static str {
        match self {
            ParentKind::Fork => "fork",
            ParentKind::Successor => "successor",
        }
    }

    pub fn from_name(name: &str) -> Result<ParentKind, JournalError> {
        match name {
            "fork" => Ok(ParentKind::Fork),
            "successor" => Ok(ParentKind::Successor),
            _ => Err(JournalError::UnknownParentKind),
        }
    }
}

impl PostRights {
    pub fn name(&self) -> &'static str {
        match self {
            PostRights::Members => "members",
            PostRights::Mods => "mods",
        }
    }

    pub fn from_name(name: &str) -> Result<PostRights, JournalError> {
        match name {
            "members" => Ok(PostRights::Members),
            "mods" => Ok(PostRights::Mods),
            _ => Err(JournalError::UnknownPostRights),
        }
    }
}

pub fn read_parent(value: &Value) -> Result<Parent, JournalError> {
    if !matches!(value, Value::Map(_)) {
        return Err(EntryError::WrongType(genesis_key::PARENT).into());
    }
    let split = get_id_list(value, parent_key::SPLIT)?;
    if split.is_empty() || split.len() > MAX_PARENTS || has_repeats(&split) {
        return Err(JournalError::BadSplit);
    }
    Ok(Parent {
        journal: get_id(value, parent_key::JOURNAL)?,
        split,
        kind: ParentKind::from_name(get_text(value, parent_key::KIND)?)?,
    })
}

/// Genesis is first, and its founder is one of a short list of admins (SPEC §13.3).
pub fn check_genesis(admins: &[Id], envelope: &Envelope) -> Result<(), JournalError> {
    if envelope.seq != 0 || !envelope.parents.is_empty() {
        return Err(JournalError::GenesisNotFirst);
    }
    if admins.is_empty() {
        return Err(JournalError::NoAdmins);
    }
    if admins.len() > MAX_ADMINS {
        return Err(JournalError::TooManyAdmins);
    }
    if has_repeats(admins) {
        return Err(JournalError::RepeatedAdmin);
    }
    match envelope.author {
        Some(founder) if admins.contains(&founder) => Ok(()),
        _ => Err(JournalError::FounderNotAdmin),
    }
}

pub fn has_repeats(ids: &[Id]) -> bool {
    ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
}

pub fn parent_value(parent: &Parent) -> Value {
    Value::Map(vec![
        (Value::Uint(parent_key::JOURNAL), id_value(&parent.journal)),
        (Value::Uint(parent_key::SPLIT), id_list(&parent.split)),
        (Value::Uint(parent_key::KIND), text(parent.kind.name())),
    ])
}

pub fn id_list(ids: &[Id]) -> Value {
    Value::Array(ids.iter().map(id_value).collect())
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
