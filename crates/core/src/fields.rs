//! Helpers to read typed fields out of a decoded CBOR map.

use crate::cbor::Value;
use crate::error::EntryError;
use crate::id::Id;
use crate::keys::PublicKey;

/// Make sure every key in the map is one we know.
pub fn check_known_keys(map: &Value, known: &[u64]) -> Result<(), EntryError> {
    let Value::Map(pairs) = map else {
        return Err(EntryError::NotAMap);
    };
    for (key, _) in pairs {
        match key {
            Value::Uint(n) if known.contains(n) => {}
            Value::Uint(n) => return Err(EntryError::UnknownField(*n)),
            _ => return Err(EntryError::NotAMap),
        }
    }
    Ok(())
}

pub fn field(map: &Value, key: u64) -> Result<&Value, EntryError> {
    map.map_get(key).ok_or(EntryError::MissingField(key))
}

pub fn get_u64(map: &Value, key: u64) -> Result<u64, EntryError> {
    match field(map, key)? {
        Value::Uint(n) => Ok(*n),
        _ => Err(EntryError::WrongType(key)),
    }
}

pub fn get_u32(map: &Value, key: u64) -> Result<u32, EntryError> {
    u32::try_from(get_u64(map, key)?).map_err(|_| EntryError::WrongType(key))
}

pub fn get_u16(map: &Value, key: u64) -> Result<u16, EntryError> {
    u16::try_from(get_u64(map, key)?).map_err(|_| EntryError::WrongType(key))
}

pub fn get_u8(map: &Value, key: u64) -> Result<u8, EntryError> {
    u8::try_from(get_u64(map, key)?).map_err(|_| EntryError::WrongType(key))
}

pub fn get_text(map: &Value, key: u64) -> Result<&str, EntryError> {
    match field(map, key)? {
        Value::Text(text) => Ok(text),
        _ => Err(EntryError::WrongType(key)),
    }
}

pub fn get_bytes(map: &Value, key: u64) -> Result<&[u8], EntryError> {
    match field(map, key)? {
        Value::Bytes(bytes) => Ok(bytes),
        _ => Err(EntryError::WrongType(key)),
    }
}

pub fn get_id(map: &Value, key: u64) -> Result<Id, EntryError> {
    Id::from_bytes(get_bytes(map, key)?)
}

pub fn get_public_key(map: &Value, key: u64) -> Result<PublicKey, EntryError> {
    PublicKey::from_bytes(get_bytes(map, key)?)
}

/// An Id or null.
pub fn get_optional_id(map: &Value, key: u64) -> Result<Option<Id>, EntryError> {
    match field(map, key)? {
        Value::Null => Ok(None),
        Value::Bytes(bytes) => Ok(Some(Id::from_bytes(bytes)?)),
        _ => Err(EntryError::WrongType(key)),
    }
}

pub fn get_id_list(map: &Value, key: u64) -> Result<Vec<Id>, EntryError> {
    let Value::Array(items) = field(map, key)? else {
        return Err(EntryError::WrongType(key));
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let Value::Bytes(bytes) = item else {
            return Err(EntryError::WrongType(key));
        };
        ids.push(Id::from_bytes(bytes)?);
    }
    Ok(ids)
}

pub fn id_value(id: &Id) -> Value {
    Value::Bytes(id.to_bytes().to_vec())
}

pub fn optional_id_value(id: &Option<Id>) -> Value {
    match id {
        Some(id) => id_value(id),
        None => Value::Null,
    }
}

/// A field that may be left out.
pub fn optional_uint(map: &Value, key: u64) -> Result<Option<u64>, EntryError> {
    match map.map_get(key) {
        None => Ok(None),
        Some(Value::Uint(n)) => Ok(Some(*n)),
        Some(_) => Err(EntryError::WrongType(key)),
    }
}

pub fn optional_text(map: &Value, key: u64) -> Result<Option<&str>, EntryError> {
    match map.map_get(key) {
        None => Ok(None),
        Some(Value::Text(text)) => Ok(Some(text)),
        Some(_) => Err(EntryError::WrongType(key)),
    }
}

pub fn optional_bool(map: &Value, key: u64) -> Result<Option<bool>, EntryError> {
    match map.map_get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(EntryError::WrongType(key)),
    }
}
