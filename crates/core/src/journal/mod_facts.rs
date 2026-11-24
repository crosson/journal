//! Facts for pin, lock, move, hide, and prune (SPEC §6.2, §13.3).

use crate::cbor::Value;
use crate::error::{EntryError, JournalError};
use crate::fields::{field, get_id, get_text, id_value, optional_bool, optional_text};
use crate::id::Id;
use crate::journal::reason::ReasonCode;
use crate::registry::{mod_hide_key, mod_lock_key, mod_move_key, mod_pin_key, mod_prune_key};

/// A reason code, or none.
fn read_reason(facts: &Value, key: u64) -> Result<Option<ReasonCode>, JournalError> {
    match optional_text(facts, key)? {
        Some(name) => Ok(Some(ReasonCode::from_name(name)?)),
        None => Ok(None),
    }
}

/// Doing something needs a reason; undoing it does not (SPEC §6.2).
fn require_reason_when(doing: bool, reason: Option<ReasonCode>) -> Result<(), JournalError> {
    match (doing, reason) {
        (true, None) => Err(JournalError::ReasonRequired),
        _ => Ok(()),
    }
}

/// Post, position (None = unpin), and reason.
pub fn read_pin(facts: &Value) -> Result<(Id, Option<u16>, Option<ReasonCode>), JournalError> {
    let post = get_id(facts, mod_pin_key::POST)?;
    let position = match field(facts, mod_pin_key::POSITION)? {
        Value::Null => None,
        Value::Uint(n) => Some(u16::try_from(*n).map_err(|_| JournalError::BadPosition)?),
        _ => return Err(JournalError::BadPosition),
    };
    let reason = read_reason(facts, mod_pin_key::REASON_CODE)?;
    require_reason_when(position.is_some(), reason)?;
    Ok((post, position, reason))
}

pub fn read_lock(facts: &Value) -> Result<(Id, bool, Option<ReasonCode>), JournalError> {
    let post = get_id(facts, mod_lock_key::POST)?;
    let locked = optional_bool(facts, mod_lock_key::LOCKED)?
        .ok_or(EntryError::MissingField(mod_lock_key::LOCKED))?;
    let reason = read_reason(facts, mod_lock_key::REASON_CODE)?;
    require_reason_when(locked, reason)?;
    Ok((post, locked, reason))
}

/// A move has no undo direction (moving back is another move), so it always needs a reason.
pub fn read_move(facts: &Value) -> Result<(Id, Id, ReasonCode), JournalError> {
    let post = get_id(facts, mod_move_key::POST)?;
    let to_topic = get_id(facts, mod_move_key::TO_TOPIC)?;
    let reason = ReasonCode::from_name(get_text(facts, mod_move_key::REASON_CODE)?)?;
    Ok((post, to_topic, reason))
}

fn with_reason(mut pairs: Vec<(Value, Value)>, key: u64, reason: &Option<ReasonCode>) -> Value {
    if let Some(reason) = reason {
        pairs.push((Value::Uint(key), Value::Text(reason.name().to_string())));
    }
    Value::Map(pairs)
}

pub fn pin_value(post: &Id, position: Option<u16>, reason: &Option<ReasonCode>) -> Value {
    let position = match position {
        Some(n) => Value::Uint(u64::from(n)),
        None => Value::Null,
    };
    let pairs = vec![
        (Value::Uint(mod_pin_key::POST), id_value(post)),
        (Value::Uint(mod_pin_key::POSITION), position),
    ];
    with_reason(pairs, mod_pin_key::REASON_CODE, reason)
}

pub fn lock_value(post: &Id, locked: bool, reason: &Option<ReasonCode>) -> Value {
    let pairs = vec![
        (Value::Uint(mod_lock_key::POST), id_value(post)),
        (Value::Uint(mod_lock_key::LOCKED), Value::Bool(locked)),
    ];
    with_reason(pairs, mod_lock_key::REASON_CODE, reason)
}

pub fn move_value(post: &Id, to_topic: &Id, reason: ReasonCode) -> Value {
    let pairs = vec![
        (Value::Uint(mod_move_key::POST), id_value(post)),
        (Value::Uint(mod_move_key::TO_TOPIC), id_value(to_topic)),
    ];
    with_reason(pairs, mod_move_key::REASON_CODE, &Some(reason))
}

pub fn read_hide(facts: &Value) -> Result<(Id, bool, Option<ReasonCode>), JournalError> {
    let target = get_id(facts, mod_hide_key::TARGET)?;
    let hidden = optional_bool(facts, mod_hide_key::HIDDEN)?
        .ok_or(EntryError::MissingField(mod_hide_key::HIDDEN))?;
    let reason = read_reason(facts, mod_hide_key::REASON_CODE)?;
    require_reason_when(hidden, reason)?;
    Ok((target, hidden, reason))
}

/// Prune can't be undone, so it always needs a reason.
pub fn read_prune(facts: &Value) -> Result<(Id, ReasonCode), JournalError> {
    let target = get_id(facts, mod_prune_key::TARGET)?;
    let reason = ReasonCode::from_name(get_text(facts, mod_prune_key::REASON_CODE)?)?;
    Ok((target, reason))
}

pub fn hide_value(target: &Id, hidden: bool, reason: &Option<ReasonCode>) -> Value {
    let pairs = vec![
        (Value::Uint(mod_hide_key::TARGET), id_value(target)),
        (Value::Uint(mod_hide_key::HIDDEN), Value::Bool(hidden)),
    ];
    with_reason(pairs, mod_hide_key::REASON_CODE, reason)
}

pub fn prune_value(target: &Id, reason: ReasonCode) -> Value {
    let pairs = vec![(Value::Uint(mod_prune_key::TARGET), id_value(target))];
    with_reason(pairs, mod_prune_key::REASON_CODE, &Some(reason))
}
