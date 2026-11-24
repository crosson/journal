//! Reading a message a peer sent. Every check runs before we trust it.

use journal_core::cbor::{Value, decode_prefix};
use journal_core::fields::{
    check_known_keys, field, get_bytes, get_id, get_id_list, get_public_key, get_u64,
};
use journal_core::{EntryError, Signature};

use super::caps::check_caps;
use super::{
    LogHead, MAX_FRAME_BYTES, Message, NODE_ID_LEN, NONCE_LEN, Part, WireError, key, kind,
};

/// The length from a frame's first 4 bytes. Check it before reading more.
pub fn frame_len(prefix: [u8; 4]) -> Result<usize, WireError> {
    let len = u32::from_be_bytes(prefix) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(WireError::TooBig);
    }
    Ok(len)
}

/// Read one message: the bytes after the length prefix.
pub fn decode_message(bytes: &[u8]) -> Result<Message, WireError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(WireError::TooBig);
    }
    let (map, used) = decode_prefix(bytes)?;
    if used != bytes.len() {
        return Err(WireError::Cbor(journal_core::CborError::TrailingBytes));
    }
    let message = read(&map)?;
    check_caps(&message)?;
    Ok(message)
}

fn read(map: &Value) -> Result<Message, WireError> {
    if !matches!(map, Value::Map(_)) {
        return Err(WireError::Field(EntryError::NotAMap));
    }
    let kind = get_u64(map, key::KIND)?;
    let fields: &[u64] = match kind {
        kind::BYE | kind::SUBSCRIBED | kind::NO_JOURNAL | kind::UNSUBSCRIBE | kind::DONE => &[],
        kind::WANT | kind::PROOF => &[key::A, key::B],
        kind::LOG => &[key::A, key::B, key::C],
        kind::LOG_HEADS => &[key::A],
        kind::AUTH => &[key::A, key::B, key::C, key::D, key::E, key::F],
        kind::HELLO..=kind::CHALLENGE => &[key::A],
        other => return Err(WireError::UnknownKind(other)),
    };
    let mut known = vec![key::KIND];
    known.extend_from_slice(fields);
    check_known_keys(map, &known)?;
    let message = match kind {
        kind::HELLO => Message::Hello {
            versions: uint_list(map, key::A)?,
        },
        kind::BYE => Message::Bye,
        kind::SUBSCRIBE => Message::Subscribe {
            journal: get_id(map, key::A)?,
        },
        kind::SUBSCRIBED => Message::Subscribed,
        kind::NO_JOURNAL => Message::NoJournal,
        kind::UNSUBSCRIBE => Message::Unsubscribe,
        kind::RECONCILE => Message::Reconcile {
            data: get_bytes(map, key::A)?.to_vec(),
        },
        kind::WANT => Message::Want {
            part: part(map, key::A)?,
            ids: get_id_list(map, key::B)?,
        },
        kind::ENTRIES => Message::Entries {
            envelopes: bytes_list(map, key::A)?,
        },
        kind::BODIES => Message::Bodies {
            bodies: bytes_list(map, key::A)?,
        },
        kind::GONE => Message::Gone {
            ids: get_id_list(map, key::A)?,
        },
        kind::WANT_LOG => Message::WantLog {
            identities: get_id_list(map, key::A)?,
        },
        kind::LOG => Message::Log {
            identity: get_id(map, key::A)?,
            entries: bytes_list(map, key::B)?,
            profile: match map.map_get(key::C) {
                Some(_) => Some(get_bytes(map, key::C)?.to_vec()),
                None => None,
            },
        },
        kind::LOG_HEADS => Message::LogHeads {
            heads: head_list(map, key::A)?,
        },
        kind::ANNOUNCE => Message::Announce {
            ids: get_id_list(map, key::A)?,
        },
        kind::PEERS => Message::Peers {
            nodes: node_list(map, key::A)?,
        },
        kind::PROOF => Message::Proof {
            envelope: get_bytes(map, key::A)?.to_vec(),
            body: get_bytes(map, key::B)?.to_vec(),
        },
        kind::DONE => Message::Done,
        kind::CHALLENGE => Message::Challenge {
            nonce: fixed(map, key::A)?,
        },
        kind::AUTH => Message::Auth {
            nonce: fixed(map, key::A)?,
            device: get_public_key(map, key::B)?,
            sig: Signature::from_bytes(get_bytes(map, key::C)?)?,
            identity: get_id(map, key::D)?,
            log: bytes_list(map, key::E)?,
            admit: match map.map_get(key::F) {
                Some(_) => Some(get_bytes(map, key::F)?.to_vec()),
                None => None,
            },
        },
        other => return Err(WireError::UnknownKind(other)),
    };
    Ok(message)
}

fn fixed(map: &Value, key: u64) -> Result<[u8; NONCE_LEN], WireError> {
    get_bytes(map, key)?
        .try_into()
        .map_err(|_| WireError::Field(EntryError::WrongType(key)))
}

fn part(map: &Value, key: u64) -> Result<Part, WireError> {
    match get_u64(map, key)? {
        0 => Ok(Part::Envelope),
        1 => Ok(Part::Body),
        _ => Err(WireError::Field(EntryError::WrongType(key))),
    }
}

fn array(map: &Value, key: u64) -> Result<&[Value], WireError> {
    match field(map, key)? {
        Value::Array(items) => Ok(items),
        _ => Err(WireError::Field(EntryError::WrongType(key))),
    }
}

fn uint_list(map: &Value, key: u64) -> Result<Vec<u64>, WireError> {
    let mut list = Vec::new();
    for item in array(map, key)? {
        let Value::Uint(n) = item else {
            return Err(WireError::Field(EntryError::WrongType(key)));
        };
        list.push(*n);
    }
    Ok(list)
}

fn bytes_list(map: &Value, key: u64) -> Result<Vec<Vec<u8>>, WireError> {
    let mut list = Vec::new();
    for item in array(map, key)? {
        let Value::Bytes(bytes) = item else {
            return Err(WireError::Field(EntryError::WrongType(key)));
        };
        list.push(bytes.clone());
    }
    Ok(list)
}

fn head_list(map: &Value, key: u64) -> Result<Vec<LogHead>, WireError> {
    let mut list = Vec::new();
    for item in array(map, key)? {
        check_known_keys(item, &[key::A, key::B, key::C])?;
        let Value::Bool(profile) = field(item, key::C)? else {
            return Err(WireError::Field(EntryError::WrongType(key::C)));
        };
        list.push(LogHead {
            identity: get_id(item, key::A)?,
            head: get_id(item, key::B)?,
            profile: *profile,
        });
    }
    Ok(list)
}

fn node_list(map: &Value, key: u64) -> Result<Vec<[u8; NODE_ID_LEN]>, WireError> {
    let mut list = Vec::new();
    for bytes in bytes_list(map, key)? {
        let node: [u8; NODE_ID_LEN] = bytes
            .try_into()
            .map_err(|_| WireError::Field(EntryError::WrongType(key)))?;
        list.push(node);
    }
    Ok(list)
}
