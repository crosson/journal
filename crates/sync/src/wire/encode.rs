//! Turning a message into bytes to send.

use journal_core::cbor::{Value, encode};
use journal_core::fields::id_value;

use super::caps::check_caps;
use super::{LogHead, MAX_FRAME_BYTES, Message, Part, WireError, key, kind};

/// The 4-byte length, then the message. Fails if the message breaks a cap,
/// so we never send what a peer must refuse.
pub fn encode_frame(message: &Message) -> Result<Vec<u8>, WireError> {
    check_caps(message).map_err(|_| WireError::CantSend)?;
    let body = encode(&to_value(message)).map_err(|_| WireError::CantSend)?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(WireError::CantSend);
    }
    let len = u32::try_from(body.len()).map_err(|_| WireError::CantSend)?;
    let mut frame = len.to_be_bytes().to_vec();
    frame.extend_from_slice(&body);
    Ok(frame)
}

fn to_value(message: &Message) -> Value {
    let (kind, fields) = match message {
        Message::Hello { versions } => (kind::HELLO, vec![(key::A, uints(versions))]),
        Message::Bye => (kind::BYE, vec![]),
        Message::Subscribe { journal } => (kind::SUBSCRIBE, vec![(key::A, id_value(journal))]),
        Message::Subscribed => (kind::SUBSCRIBED, vec![]),
        Message::NoJournal => (kind::NO_JOURNAL, vec![]),
        Message::Unsubscribe => (kind::UNSUBSCRIBE, vec![]),
        Message::Reconcile { data } => (kind::RECONCILE, vec![(key::A, bytes(data))]),
        Message::Want { part, ids } => (
            kind::WANT,
            vec![(key::A, part_value(*part)), (key::B, id_list(ids))],
        ),
        Message::Entries { envelopes } => (kind::ENTRIES, vec![(key::A, bytes_list(envelopes))]),
        Message::Bodies { bodies } => (kind::BODIES, vec![(key::A, bytes_list(bodies))]),
        Message::Gone { ids } => (kind::GONE, vec![(key::A, id_list(ids))]),
        Message::WantLog { identities } => (kind::WANT_LOG, vec![(key::A, id_list(identities))]),
        Message::Log {
            identity,
            entries,
            profile,
        } => {
            let mut fields = vec![(key::A, id_value(identity)), (key::B, bytes_list(entries))];
            if let Some(profile) = profile {
                fields.push((key::C, bytes(profile)));
            }
            (kind::LOG, fields)
        }
        Message::LogHeads { heads } => (kind::LOG_HEADS, vec![(key::A, head_list(heads))]),
        Message::Announce { ids } => (kind::ANNOUNCE, vec![(key::A, id_list(ids))]),
        Message::Peers { nodes } => (
            kind::PEERS,
            vec![(
                key::A,
                Value::Array(nodes.iter().map(|n| bytes(n)).collect()),
            )],
        ),
        Message::Proof { envelope, body } => (
            kind::PROOF,
            vec![(key::A, bytes(envelope)), (key::B, bytes(body))],
        ),
        Message::Done => (kind::DONE, vec![]),
        Message::Challenge { nonce } => (kind::CHALLENGE, vec![(key::A, bytes(nonce))]),
        Message::Auth {
            nonce,
            device,
            sig,
            identity,
            log,
            admit,
        } => {
            let mut fields = vec![
                (key::A, bytes(nonce)),
                (key::B, bytes(device.as_bytes())),
                (key::C, bytes(sig.as_bytes())),
                (key::D, id_value(identity)),
                (key::E, bytes_list(log)),
            ];
            if let Some(admit) = admit {
                fields.push((key::F, bytes(admit)));
            }
            (kind::AUTH, fields)
        }
    };
    let mut map = vec![(Value::Uint(key::KIND), Value::Uint(kind))];
    map.extend(fields.into_iter().map(|(k, v)| (Value::Uint(k), v)));
    Value::Map(map)
}

fn part_value(part: Part) -> Value {
    match part {
        Part::Envelope => Value::Uint(0),
        Part::Body => Value::Uint(1),
    }
}

fn bytes(data: &[u8]) -> Value {
    Value::Bytes(data.to_vec())
}

fn uints(list: &[u64]) -> Value {
    Value::Array(list.iter().map(|n| Value::Uint(*n)).collect())
}

fn id_list(ids: &[journal_core::Id]) -> Value {
    Value::Array(ids.iter().map(id_value).collect())
}

/// Each head as `{ A: identity, B: head, C: profile }`.
fn head_list(heads: &[LogHead]) -> Value {
    let one = |head: &LogHead| {
        Value::Map(vec![
            (Value::Uint(key::A), id_value(&head.identity)),
            (Value::Uint(key::B), id_value(&head.head)),
            (Value::Uint(key::C), Value::Bool(head.profile)),
        ])
    };
    Value::Array(heads.iter().map(one).collect())
}

fn bytes_list(list: &[Vec<u8>]) -> Value {
    Value::Array(list.iter().map(|item| bytes(item)).collect())
}
