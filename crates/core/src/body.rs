//! The body: an entry's content, stored apart from the envelope (SPEC §13.1).

use crate::cbor::{self, Value};
use crate::envelope::Envelope;
use crate::error::EntryError;
use crate::fields::{check_known_keys, field, get_bytes};
use crate::id::Id;
use crate::limits::MAX_ENTRY_BYTES;
use crate::registry::body_key as key;

pub const NONCE_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// Random bytes so a deleted body can't be guessed from its hash.
    pub nonce: [u8; NONCE_LEN],
    /// Type-specific fields. Must be a map.
    pub content: Value,
}

impl Body {
    pub fn to_value(&self) -> Value {
        Value::Map(vec![
            (Value::Uint(key::NONCE), Value::Bytes(self.nonce.to_vec())),
            (Value::Uint(key::CONTENT), self.content.clone()),
        ])
    }

    pub fn encode(&self) -> Result<Vec<u8>, EntryError> {
        if !matches!(self.content, Value::Map(_)) {
            return Err(EntryError::ContentNotAMap);
        }
        let bytes = cbor::encode(&self.to_value())?;
        if bytes.len() > MAX_ENTRY_BYTES {
            return Err(EntryError::TooLarge);
        }
        Ok(bytes)
    }

    /// The hash to put in the envelope's `body_hash`.
    pub fn hash(&self) -> Result<Id, EntryError> {
        Ok(Id::hash_of(&self.encode()?))
    }

    pub fn decode(bytes: &[u8]) -> Result<Body, EntryError> {
        let map = cbor::decode(bytes)?;
        check_known_keys(&map, &key::ALL)?;
        let nonce: [u8; NONCE_LEN] = get_bytes(&map, key::NONCE)?
            .try_into()
            .map_err(|_| EntryError::WrongType(key::NONCE))?;
        let content = field(&map, key::CONTENT)?.clone();
        if !matches!(content, Value::Map(_)) {
            return Err(EntryError::ContentNotAMap);
        }
        Ok(Body { nonce, content })
    }
}

/// Check that body bytes match the envelope's `body_len` and `body_hash`, then decode them.
pub fn check_body(envelope: &Envelope, bytes: &[u8]) -> Result<Body, EntryError> {
    let Some(body_hash) = envelope.body_hash else {
        return Err(EntryError::NoBodyExpected);
    };
    if bytes.len() > MAX_ENTRY_BYTES {
        return Err(EntryError::TooLarge);
    }
    if u32::try_from(bytes.len()) != Ok(envelope.body_len) {
        return Err(EntryError::BodyLenMismatch);
    }
    if Id::hash_of(bytes) != body_hash {
        return Err(EntryError::BodyHashMismatch);
    }
    Body::decode(bytes)
}
