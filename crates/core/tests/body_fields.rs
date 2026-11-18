// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{test_body, test_envelope, test_key};
use journal_core::cbor::{self, Value};
use journal_core::registry::envelope_key;
use journal_core::{EntryError, Envelope, Id, SecretKey, check_body, open_envelope, sign_envelope};

/// A valid envelope with no body, like a star.
fn no_body_envelope() -> Envelope {
    let key = test_key();
    let mut envelope = test_envelope(&key, &test_body("x"));
    envelope.entry_type = "star.set".to_string();
    envelope.body_hash = None;
    envelope.body_len = 0;
    envelope
}

#[test]
fn entry_without_body_round_trips() {
    let key = test_key();
    let signed = sign_envelope(no_body_envelope(), &key).unwrap();
    let opened = open_envelope(&signed.to_bytes()).unwrap();
    assert_eq!(opened, signed);
    assert_eq!(opened.envelope.body_hash, None);
    assert_eq!(opened.envelope.body_len, 0);
}

#[test]
fn entry_without_body_refuses_any_body() {
    let envelope = no_body_envelope();
    let bytes = test_body("x").encode().unwrap();
    assert_eq!(
        check_body(&envelope, &bytes),
        Err(EntryError::NoBodyExpected)
    );
    assert_eq!(check_body(&envelope, &[]), Err(EntryError::NoBodyExpected));
}

#[test]
fn body_hash_and_body_len_must_agree() {
    let key = test_key();
    let good = test_envelope(&key, &test_body("x"));
    let hash = Some(Id::hash_of(b"body"));
    let cases = [
        (None, 0, Ok(())),
        (None, 1, Err(EntryError::BadBodyLen)),
        (None, u32::MAX, Err(EntryError::BadBodyLen)),
        (hash, 0, Err(EntryError::BadBodyLen)),
        (hash, 1, Ok(())),
        (hash, 64 * 1024, Ok(())),
        (hash, 64 * 1024 + 1, Err(EntryError::BadBodyLen)),
        (hash, u32::MAX, Err(EntryError::BadBodyLen)),
    ];
    for (body_hash, body_len, want) in cases {
        let mut e = good.clone();
        e.body_hash = body_hash;
        e.body_len = body_len;
        assert_eq!(e.check(), want, "{body_hash:?} {body_len}");
    }
}

#[test]
fn body_with_wrong_length_is_refused() {
    let key = test_key();
    let body = test_body("hello");
    let bytes = body.encode().unwrap();
    for wrong in [1, bytes.len() as u32 - 1, bytes.len() as u32 + 1] {
        let mut envelope = test_envelope(&key, &body);
        envelope.body_len = wrong;
        assert_eq!(
            check_body(&envelope, &bytes),
            Err(EntryError::BodyLenMismatch),
            "{wrong}"
        );
    }
}

#[test]
fn facts_must_be_a_map() {
    let key = test_key();
    let good = test_envelope(&key, &test_body("x"));
    let not_maps = [
        Value::Null,
        Value::Uint(0),
        Value::Text("facts".to_string()),
        Value::Array(Vec::new()),
        Value::Bytes(Vec::new()),
    ];
    for facts in not_maps {
        let mut e = good.clone();
        e.facts = facts.clone();
        assert_eq!(e.check(), Err(EntryError::FactsNotAMap), "{facts:?}");
    }
    let mut e = good;
    e.facts = Value::Map(Vec::new());
    assert_eq!(e.check(), Ok(()));
}

/// Unknown fact keys are kept, since they are part of the signed bytes (SPEC §13.5).
#[test]
fn unknown_facts_are_kept() {
    let key = test_key();
    let mut envelope = test_envelope(&key, &test_body("x"));
    envelope.facts = Value::Map(vec![
        (Value::Uint(0), Value::Text("known".to_string())),
        (Value::Uint(900), Value::Bool(true)),
    ]);
    let signed = sign_envelope(envelope.clone(), &key).unwrap();
    let opened = open_envelope(&signed.to_bytes()).unwrap();
    assert_eq!(opened.envelope, envelope);
}

/// Sign hand-built envelope bytes, so we test the decoder and not just `check`.
fn sign_raw(key: &SecretKey, bytes: &[u8]) -> Vec<u8> {
    let mut wire = bytes.to_vec();
    wire.extend_from_slice(key.sign_entry_id(&Id::hash_of(bytes)).as_bytes());
    wire
}

fn wire_with(field: u64, value: Option<Value>) -> Vec<u8> {
    let key = test_key();
    let Value::Map(mut pairs) = test_envelope(&key, &test_body("x")).to_value() else {
        panic!("envelope is not a map");
    };
    pairs.retain(|(k, _)| *k != Value::Uint(field));
    if let Some(value) = value {
        pairs.push((Value::Uint(field), value));
    }
    sign_raw(&key, &cbor::encode(&Value::Map(pairs)).unwrap())
}

#[test]
fn decoder_checks_new_fields_even_when_signed() {
    let cases = [
        (
            envelope_key::FACTS,
            None,
            EntryError::MissingField(envelope_key::FACTS),
        ),
        (
            envelope_key::BODY_LEN,
            None,
            EntryError::MissingField(envelope_key::BODY_LEN),
        ),
        (
            envelope_key::FACTS,
            Some(Value::Uint(1)),
            EntryError::FactsNotAMap,
        ),
        (
            envelope_key::BODY_LEN,
            Some(Value::Text("10".to_string())),
            EntryError::WrongType(envelope_key::BODY_LEN),
        ),
        (
            envelope_key::BODY_LEN,
            Some(Value::Uint(u64::from(u32::MAX) + 1)),
            EntryError::WrongType(envelope_key::BODY_LEN),
        ),
        (
            envelope_key::BODY_LEN,
            Some(Value::Uint(0)),
            EntryError::BadBodyLen,
        ),
        (
            envelope_key::BODY_HASH,
            Some(Value::Null),
            EntryError::BadBodyLen,
        ),
        (
            envelope_key::BODY_HASH,
            None,
            EntryError::MissingField(envelope_key::BODY_HASH),
        ),
    ];
    for (field, value, want) in cases {
        let wire = wire_with(field, value.clone());
        assert_eq!(open_envelope(&wire), Err(want), "{field} {value:?}");
    }
}
