//! The envelope: the signed header every entry has (SPEC §13.1).

use crate::cbor::{self, Value};
use crate::error::EntryError;
use crate::fields::{
    check_known_keys, field, get_id_list, get_optional_id, get_public_key, get_text, get_u8,
    get_u16, get_u32, get_u64, id_value, optional_id_value,
};
use crate::id::Id;
use crate::keys::PublicKey;
use crate::limits::{MAX_ENTRY_BYTES, MAX_PARENTS, MAX_TYPE_LEN};
use crate::registry::{
    ENVELOPE_V1, ID_INCEPTION, JOURNAL_GENESIS, SIG_ED25519, envelope_key as key,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    pub version: u16,
    /// Null only in a log's first entry (SPEC §13.1).
    pub log: Option<Id>,
    pub entry_type: String,
    pub type_version: u16,
    /// Null only in `id.inception`.
    pub author: Option<Id>,
    pub signer: PublicKey,
    pub alg: u8,
    pub seq: u64,
    pub prev: Option<Id>,
    pub parents: Vec<Id>,
    pub ts: u64,
    /// Everything validation needs for this type. Must be a map. Kept forever.
    pub facts: Value,
    /// Null when the type has no words (SPEC §13.1).
    pub body_hash: Option<Id>,
    /// Encoded body length, so size limits can be checked without the body. 0 when none.
    pub body_len: u32,
}

impl Envelope {
    pub fn to_value(&self) -> Value {
        let parents = self.parents.iter().map(id_value).collect();
        Value::Map(vec![
            (Value::Uint(key::V), Value::Uint(u64::from(self.version))),
            (Value::Uint(key::LOG), optional_id_value(&self.log)),
            (Value::Uint(key::TYPE), Value::Text(self.entry_type.clone())),
            (
                Value::Uint(key::TV),
                Value::Uint(u64::from(self.type_version)),
            ),
            (Value::Uint(key::AUTHOR), optional_id_value(&self.author)),
            (
                Value::Uint(key::SIGNER),
                Value::Bytes(self.signer.as_bytes().to_vec()),
            ),
            (Value::Uint(key::ALG), Value::Uint(u64::from(self.alg))),
            (Value::Uint(key::SEQ), Value::Uint(self.seq)),
            (Value::Uint(key::PREV), optional_id_value(&self.prev)),
            (Value::Uint(key::PARENTS), Value::Array(parents)),
            (Value::Uint(key::TS), Value::Uint(self.ts)),
            (
                Value::Uint(key::BODY_HASH),
                optional_id_value(&self.body_hash),
            ),
            (Value::Uint(key::FACTS), self.facts.clone()),
            (
                Value::Uint(key::BODY_LEN),
                Value::Uint(u64::from(self.body_len)),
            ),
        ])
    }

    pub fn encode(&self) -> Result<Vec<u8>, EntryError> {
        Ok(cbor::encode(&self.to_value())?)
    }

    /// Read an envelope from a decoded map. Unknown fields are refused.
    pub fn from_value(map: &Value) -> Result<Envelope, EntryError> {
        check_known_keys(map, &key::ALL)?;
        let envelope = Envelope {
            version: get_u16(map, key::V)?,
            log: get_optional_id(map, key::LOG)?,
            entry_type: get_text(map, key::TYPE)?.to_string(),
            type_version: get_u16(map, key::TV)?,
            author: get_optional_id(map, key::AUTHOR)?,
            signer: get_public_key(map, key::SIGNER)?,
            alg: get_u8(map, key::ALG)?,
            seq: get_u64(map, key::SEQ)?,
            prev: get_optional_id(map, key::PREV)?,
            parents: get_id_list(map, key::PARENTS)?,
            ts: get_u64(map, key::TS)?,
            facts: field(map, key::FACTS)?.clone(),
            body_hash: get_optional_id(map, key::BODY_HASH)?,
            body_len: get_u32(map, key::BODY_LEN)?,
        };
        envelope.check()?;
        Ok(envelope)
    }

    /// Rules that only need the envelope itself.
    pub fn check(&self) -> Result<(), EntryError> {
        if self.version != ENVELOPE_V1 {
            return Err(EntryError::UnknownVersion);
        }
        if self.alg != SIG_ED25519 {
            return Err(EntryError::UnknownSigAlg);
        }
        check_type_name(&self.entry_type)?;
        check_log(&self.entry_type, self.log.is_some())?;
        check_author(&self.entry_type, self.author.is_some())?;
        check_sequence(self.seq, self.prev.is_some())?;
        check_parents(&self.parents)?;
        check_facts(&self.facts)?;
        check_body_fields(self.body_hash.is_some(), self.body_len)
    }
}

/// Type names are short ASCII like "post.create" or "x.solved".
fn check_type_name(name: &str) -> Result<(), EntryError> {
    let ok_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_';
    if name.is_empty() || name.len() > MAX_TYPE_LEN || !name.chars().all(ok_char) {
        return Err(EntryError::BadType);
    }
    Ok(())
}

/// A log's first entry can't name its own log, since the log's ID is that entry's hash.
fn check_log(entry_type: &str, has_log: bool) -> Result<(), EntryError> {
    let starts_a_log = entry_type == JOURNAL_GENESIS || entry_type == ID_INCEPTION;
    match (starts_a_log, has_log) {
        (true, true) => Err(EntryError::LogShouldBeNull),
        (false, false) => Err(EntryError::LogIsNull),
        _ => Ok(()),
    }
}

/// `id.inception` can't name its author, since the identity ID is that entry's hash.
fn check_author(entry_type: &str, has_author: bool) -> Result<(), EntryError> {
    let makes_identity = entry_type == ID_INCEPTION;
    match (makes_identity, has_author) {
        (true, true) => Err(EntryError::AuthorShouldBeNull),
        (false, false) => Err(EntryError::AuthorIsNull),
        _ => Ok(()),
    }
}

fn check_facts(facts: &Value) -> Result<(), EntryError> {
    if !matches!(facts, Value::Map(_)) {
        return Err(EntryError::FactsNotAMap);
    }
    Ok(())
}

/// No body means length 0. A body means a length from 1 up to the entry limit.
fn check_body_fields(has_body: bool, body_len: u32) -> Result<(), EntryError> {
    let len = usize::try_from(body_len).map_err(|_| EntryError::BadBodyLen)?;
    let ok = match has_body {
        false => len == 0,
        true => len > 0 && len <= MAX_ENTRY_BYTES,
    };
    if !ok {
        return Err(EntryError::BadBodyLen);
    }
    Ok(())
}

/// A signer's first entry in a log is seq 0 with no prev. Every later one has a prev.
fn check_sequence(seq: u64, has_prev: bool) -> Result<(), EntryError> {
    if (seq == 0) == has_prev {
        return Err(EntryError::BadSequence);
    }
    Ok(())
}

fn check_parents(parents: &[Id]) -> Result<(), EntryError> {
    if parents.len() > MAX_PARENTS {
        return Err(EntryError::TooManyParents);
    }
    for (i, parent) in parents.iter().enumerate() {
        if parents[..i].contains(parent) {
            return Err(EntryError::DuplicateParent);
        }
    }
    Ok(())
}
