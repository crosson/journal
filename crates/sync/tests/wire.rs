// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../core/tests/common/mod.rs"]
mod common;

use common::{from_hex, lookup, named_values, to_hex};
use journal_core::cbor::{Value, encode};
use journal_core::fields::id_value;
use journal_core::{CborError, EntryError, Id, SecretKey, Signature};
use journal_sync::wire::*;

const VECTORS: &str = include_str!("../../../tests/vectors/wire.txt");

fn id(n: u8) -> Id {
    Id::hash_of(&[n])
}

/// One of every message, with small fixed contents.
fn samples() -> Vec<(&'static str, Message)> {
    vec![
        ("hello", Message::Hello { versions: vec![1] }),
        ("bye", Message::Bye),
        ("subscribe", Message::Subscribe { journal: id(1) }),
        ("subscribed", Message::Subscribed),
        ("no_journal", Message::NoJournal),
        ("unsubscribe", Message::Unsubscribe),
        (
            "reconcile",
            Message::Reconcile {
                data: vec![0x61, 0x00],
            },
        ),
        (
            "want",
            Message::Want {
                part: Part::Body,
                ids: vec![id(2), id(3)],
            },
        ),
        (
            "entries",
            Message::Entries {
                envelopes: vec![vec![1, 2, 3]],
            },
        ),
        (
            "bodies",
            Message::Bodies {
                bodies: vec![vec![4], vec![5, 6]],
            },
        ),
        ("gone", Message::Gone { ids: vec![id(4)] }),
        (
            "want_log",
            Message::WantLog {
                identities: vec![id(5)],
            },
        ),
        (
            "log",
            Message::Log {
                identity: id(6),
                entries: vec![vec![7]],
                profile: None,
            },
        ),
        (
            "log_with_profile",
            Message::Log {
                identity: id(6),
                entries: vec![vec![7]],
                profile: Some(vec![20]),
            },
        ),
        (
            "log_heads",
            Message::LogHeads {
                heads: vec![
                    LogHead {
                        identity: id(21),
                        head: id(22),
                        profile: true,
                    },
                    LogHead {
                        identity: id(23),
                        head: id(24),
                        profile: false,
                    },
                ],
            },
        ),
        ("announce", Message::Announce { ids: vec![id(7)] }),
        (
            "peers",
            Message::Peers {
                nodes: vec![[9; NODE_ID_LEN]],
            },
        ),
        (
            "proof",
            Message::Proof {
                envelope: vec![8],
                body: vec![9],
            },
        ),
        ("challenge", Message::Challenge { nonce: [10; 32] }),
        ("done", Message::Done),
        ("auth", auth(None)),
        ("auth_with_admit", auth(Some(vec![13]))),
    ]
}

fn auth(admit: Option<Vec<u8>>) -> Message {
    Message::Auth {
        nonce: [11; 32],
        device: SecretKey::from_bytes(&[12; 32]).public_key(),
        sig: Signature::from_bytes(&[14; 64]).unwrap(),
        identity: id(8),
        log: vec![vec![15], vec![16]],
        admit,
    }
}

/// Read a whole frame the way a connection would.
fn read_frame(frame: &[u8]) -> Result<Message, WireError> {
    let prefix: [u8; 4] = frame[..4].try_into().unwrap();
    let len = frame_len(prefix)?;
    assert_eq!(len, frame.len() - 4);
    decode_message(&frame[4..])
}

#[test]
fn every_message_round_trips() {
    for (name, message) in samples() {
        let frame = encode_frame(&message).unwrap();
        assert_eq!(read_frame(&frame).unwrap(), message, "{name}");
    }
}

#[test]
fn frames_match_the_test_vectors() {
    let values = named_values(VECTORS);
    for (name, message) in samples() {
        let frame = encode_frame(&message).unwrap();
        assert_eq!(to_hex(&frame), lookup(&values, name), "{name}");
        let read = read_frame(&from_hex(lookup(&values, name))).unwrap();
        assert_eq!(read, message, "{name}");
    }
}

/// Regenerate the vectors, only on purpose:
/// cargo test -p journal-sync --test wire print_wire_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_wire_vectors() {
    for (name, message) in samples() {
        println!("{name} = {}", to_hex(&encode_frame(&message).unwrap()));
    }
}

/// Encode a hand-made map, as a peer could send anything.
fn raw(pairs: Vec<(u64, Value)>) -> Vec<u8> {
    let map = pairs
        .into_iter()
        .map(|(k, v)| (Value::Uint(k), v))
        .collect();
    encode(&Value::Map(map)).unwrap()
}

fn ids(n: usize) -> Value {
    let one = |i: usize| Value::Bytes(Id::hash_of(&i.to_be_bytes()).to_bytes().to_vec());
    Value::Array((0..n).map(one).collect())
}

fn heads(n: usize) -> Value {
    let one = Value::Map(vec![
        (Value::Uint(1), id_value(&id(1))),
        (Value::Uint(2), id_value(&id(2))),
        (Value::Uint(3), Value::Bool(false)),
    ]);
    Value::Array(vec![one; n])
}

fn list_of(bytes: Vec<u8>) -> Value {
    Value::Array(vec![Value::Bytes(bytes)])
}

#[test]
fn bad_messages_are_refused() {
    let cases: Vec<(&str, Vec<u8>, WireError)> = vec![
        (
            "unknown kind",
            raw(vec![(0, Value::Uint(99))]),
            WireError::UnknownKind(99),
        ),
        (
            "unknown key",
            raw(vec![(0, Value::Uint(1)), (5, Value::Null)]),
            WireError::Field(EntryError::UnknownField(5)),
        ),
        (
            "missing field",
            raw(vec![(0, Value::Uint(2))]),
            WireError::Field(EntryError::MissingField(1)),
        ),
        (
            "bad part",
            raw(vec![(0, Value::Uint(7)), (1, Value::Uint(2)), (2, ids(1))]),
            WireError::Field(EntryError::WrongType(1)),
        ),
        (
            "short node ID",
            raw(vec![(0, Value::Uint(14)), (1, list_of(vec![1; 31]))]),
            WireError::Field(EntryError::WrongType(1)),
        ),
        (
            "too many IDs",
            raw(vec![(0, Value::Uint(13)), (1, ids(MAX_IDS + 1))]),
            WireError::TooMany,
        ),
        (
            "empty body",
            raw(vec![(0, Value::Uint(9)), (1, list_of(vec![]))]),
            WireError::TooBig,
        ),
        (
            "short nonce",
            raw(vec![(0, Value::Uint(16)), (1, Value::Bytes(vec![1; 31]))]),
            WireError::Field(EntryError::WrongType(1)),
        ),
        (
            "too many log heads",
            raw(vec![(0, Value::Uint(19)), (1, heads(MAX_HEADS + 1))]),
            WireError::TooMany,
        ),
        (
            "a log head with no profile flag",
            raw(vec![
                (0, Value::Uint(19)),
                (
                    1,
                    Value::Array(vec![Value::Map(vec![
                        (Value::Uint(1), id_value(&id(1))),
                        (Value::Uint(2), id_value(&id(2))),
                        (Value::Uint(3), Value::Uint(1)),
                    ])]),
                ),
            ]),
            WireError::Field(EntryError::WrongType(3)),
        ),
        (
            "a profile body that is too big",
            raw(vec![
                (0, Value::Uint(12)),
                (1, id_value(&id(1))),
                (2, list_of(vec![1])),
                (3, Value::Bytes(vec![1; 5000])),
            ]),
            WireError::TooBig,
        ),
        (
            "not a map",
            encode(&Value::Uint(1)).unwrap(),
            WireError::Field(EntryError::NotAMap),
        ),
    ];
    for (name, bytes, expected) in cases {
        assert_eq!(decode_message(&bytes), Err(expected), "{name}");
    }
}

#[test]
fn encodings_that_are_not_canonical_are_refused() {
    let mut bytes = encode_frame(&Message::Bye).unwrap()[4..].to_vec();
    bytes.push(0);
    let trailing = WireError::Cbor(CborError::TrailingBytes);
    assert_eq!(decode_message(&bytes), Err(trailing));
    // {1: [], 0: 13}: keys out of order.
    let unsorted = from_hex("a20180000d");
    assert!(matches!(decode_message(&unsorted), Err(WireError::Cbor(_))));
}

#[test]
fn frame_lengths_are_checked_before_reading() {
    assert_eq!(frame_len([0, 0, 0, 0]), Err(WireError::TooBig));
    let too_big = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
    assert_eq!(frame_len(too_big), Err(WireError::TooBig));
    let ok = u32::try_from(MAX_FRAME_BYTES).unwrap().to_be_bytes();
    assert_eq!(frame_len(ok), Ok(MAX_FRAME_BYTES));
    let huge = vec![0; MAX_FRAME_BYTES + 1];
    assert_eq!(decode_message(&huge), Err(WireError::TooBig));
}

#[test]
fn we_never_send_what_a_peer_must_refuse() {
    let too_many = Message::Gone {
        ids: vec![id(1); MAX_IDS + 1],
    };
    assert_eq!(encode_frame(&too_many), Err(WireError::CantSend));
    // Under each cap, but too big together.
    let huge = Message::Bodies {
        bodies: vec![vec![1; 60_000]; 20],
    };
    assert_eq!(encode_frame(&huge), Err(WireError::CantSend));
}

/// Seed inputs for the session fuzz target: a flags byte, then frames.
/// cargo test -p journal-sync --test wire print_session_seeds -- --ignored --nocapture
#[test]
#[ignore]
fn print_session_seeds() {
    let hello = encode_frame(&Message::Hello { versions: vec![1] }).unwrap();
    let subscribe = encode_frame(&Message::Subscribe { journal: id(1) }).unwrap();
    let want = encode_frame(&Message::Want {
        part: Part::Envelope,
        ids: vec![id(2)],
    })
    .unwrap();
    let seed = [vec![3u8], hello, subscribe, want].concat();
    println!("{}", to_hex(&seed));
}
