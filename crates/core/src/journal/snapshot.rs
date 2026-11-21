//! A successor's snapshot (SPEC §7.3): its starting state, in parts that
//! follow its genesis on the creator's device.

use std::collections::BTreeSet;

use crate::cbor::Value;
use crate::error::JournalError;
use crate::fields::{get_id, get_id_list, get_u16, id_value, optional_uint};
use crate::id::Id;
use crate::journal::genesis::has_repeats;
use crate::limits::MAX_SNAPSHOT_PARTS;
use crate::registry::{journal_snapshot_key, snapshot_member_key, snapshot_pin_key};

/// One part of a snapshot. Every list may be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotPart {
    /// 1 to `of`.
    pub part: u16,
    pub of: u16,
    pub mods: Vec<Id>,
    pub members: Vec<SnapshotMember>,
    pub pinned: Vec<SnapshotPin>,
    /// Old entries brought along, oldest first: the order says which came
    /// before which, since their own past stays behind.
    pub carried: Vec<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotMember {
    pub identity: Id,
    /// Who invited them, so branch revokes still work.
    pub invited_by: Option<Id>,
    /// Posts still needed to graduate. None: not on probation.
    pub needs: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotPin {
    pub post: Id,
    pub position: u16,
}

/// What a whole snapshot says, once all its parts are in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotStart {
    /// The last part: everything after the snapshot has seen it.
    pub end: Id,
    pub mods: Vec<Id>,
    pub members: Vec<SnapshotMember>,
    pub pinned: Vec<SnapshotPin>,
    /// Every entry it lists from the old journal.
    pub carried: BTreeSet<Id>,
}

pub fn read_snapshot(facts: &Value) -> Result<SnapshotPart, JournalError> {
    let part = get_u16(facts, journal_snapshot_key::PART)?;
    let of = get_u16(facts, journal_snapshot_key::OF)?;
    if part == 0 || part > of || of > MAX_SNAPSHOT_PARTS {
        return Err(JournalError::BadSnapshot);
    }
    let mods = optional_ids(facts, journal_snapshot_key::MODS)?;
    let carried = optional_ids(facts, journal_snapshot_key::CARRIED)?;
    if has_repeats(&mods) || has_repeats(&carried) {
        return Err(JournalError::BadSnapshot);
    }
    let mut members = Vec::new();
    for item in optional_list(facts, journal_snapshot_key::MEMBERS)? {
        members.push(read_member(item)?);
    }
    let mut pinned = Vec::new();
    for item in optional_list(facts, journal_snapshot_key::PINNED)? {
        pinned.push(SnapshotPin {
            post: get_id(item, snapshot_pin_key::POST)?,
            position: get_u16(item, snapshot_pin_key::POSITION)?,
        });
    }
    Ok(SnapshotPart {
        part,
        of,
        mods,
        members,
        pinned,
        carried,
    })
}

fn read_member(item: &Value) -> Result<SnapshotMember, JournalError> {
    let invited_by = match item.map_get(snapshot_member_key::INVITED_BY) {
        Some(_) => Some(get_id(item, snapshot_member_key::INVITED_BY)?),
        None => None,
    };
    let needs = match optional_uint(item, snapshot_member_key::NEEDS)? {
        Some(n) => Some(u16::try_from(n).map_err(|_| JournalError::BadSnapshot)?),
        None => None,
    };
    Ok(SnapshotMember {
        identity: get_id(item, snapshot_member_key::IDENTITY)?,
        invited_by,
        needs,
    })
}

fn optional_ids(facts: &Value, key: u64) -> Result<Vec<Id>, JournalError> {
    match facts.map_get(key) {
        Some(_) => Ok(get_id_list(facts, key)?),
        None => Ok(Vec::new()),
    }
}

fn optional_list(facts: &Value, key: u64) -> Result<&[Value], JournalError> {
    match facts.map_get(key) {
        None => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(JournalError::BadSnapshot),
    }
}

pub fn snapshot_value(part: &SnapshotPart) -> Value {
    let mut pairs = vec![
        (
            Value::Uint(journal_snapshot_key::PART),
            Value::Uint(u64::from(part.part)),
        ),
        (
            Value::Uint(journal_snapshot_key::OF),
            Value::Uint(u64::from(part.of)),
        ),
    ];
    if !part.mods.is_empty() {
        pairs.push(ids(journal_snapshot_key::MODS, &part.mods));
    }
    if !part.members.is_empty() {
        let members = part.members.iter().map(member_value).collect();
        pairs.push((
            Value::Uint(journal_snapshot_key::MEMBERS),
            Value::Array(members),
        ));
    }
    if !part.pinned.is_empty() {
        let pins = part
            .pinned
            .iter()
            .map(|pin| {
                Value::Map(vec![
                    (Value::Uint(snapshot_pin_key::POST), id_value(&pin.post)),
                    (
                        Value::Uint(snapshot_pin_key::POSITION),
                        Value::Uint(u64::from(pin.position)),
                    ),
                ])
            })
            .collect();
        pairs.push((
            Value::Uint(journal_snapshot_key::PINNED),
            Value::Array(pins),
        ));
    }
    if !part.carried.is_empty() {
        pairs.push(ids(journal_snapshot_key::CARRIED, &part.carried));
    }
    Value::Map(pairs)
}

fn member_value(member: &SnapshotMember) -> Value {
    let mut pairs = vec![(
        Value::Uint(snapshot_member_key::IDENTITY),
        id_value(&member.identity),
    )];
    if let Some(inviter) = &member.invited_by {
        pairs.push((
            Value::Uint(snapshot_member_key::INVITED_BY),
            id_value(inviter),
        ));
    }
    if let Some(needs) = member.needs {
        pairs.push((
            Value::Uint(snapshot_member_key::NEEDS),
            Value::Uint(u64::from(needs)),
        ));
    }
    Value::Map(pairs)
}

fn ids(key: u64, list: &[Id]) -> (Value, Value) {
    (
        Value::Uint(key),
        Value::Array(list.iter().map(id_value).collect()),
    )
}
