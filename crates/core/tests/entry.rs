// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{test_body, test_envelope, test_key};
use journal_core::cbor::{self, Value};
use journal_core::registry::envelope_key;
use journal_core::{
    Body, CborError, EntryError, Id, SecretKey, check_body, open_envelope, sign_envelope,
};

#[test]
fn build_sign_encode_decode_check() {
    let key = test_key();
    let body = test_body("Hello, journal!");
    let envelope = test_envelope(&key, &body);

    let signed = sign_envelope(envelope.clone(), &key).unwrap();
    let wire = signed.to_bytes();
    let body_bytes = body.encode().unwrap();

    let opened = open_envelope(&wire).unwrap();
    assert_eq!(opened, signed);
    assert_eq!(opened.envelope, envelope);
    assert_eq!(opened.id, Id::hash_of(opened.envelope_bytes()));
    assert_eq!(check_body(&opened.envelope, &body_bytes).unwrap(), body);
}

#[test]
fn every_flipped_byte_is_caught() {
    let key = test_key();
    let body = test_body("tamper test");
    let wire = sign_envelope(test_envelope(&key, &body), &key)
        .unwrap()
        .to_bytes();
    for i in 0..wire.len() {
        let mut bad = wire.clone();
        bad[i] ^= 0x01;
        assert!(
            open_envelope(&bad).is_err(),
            "flip at byte {i} was accepted"
        );
    }
}

#[test]
fn changed_body_is_caught() {
    let key = test_key();
    let body = test_body("original");
    let envelope = test_envelope(&key, &body);
    // Same length, so only the hash check can catch it.
    let other = test_body("changed!").encode().unwrap();
    assert_eq!(
        check_body(&envelope, &other),
        Err(EntryError::BodyHashMismatch)
    );
}

#[test]
fn signature_from_another_key_is_caught() {
    let key = test_key();
    let body = test_body("x");
    let signed = sign_envelope(test_envelope(&key, &body), &key).unwrap();
    let other = SecretKey::from_bytes(&[9u8; 32]);
    let mut wire = signed.envelope_bytes().to_vec();
    wire.extend_from_slice(other.sign_entry_id(&signed.id).as_bytes());
    assert_eq!(open_envelope(&wire), Err(EntryError::BadSignature));
}

#[test]
fn signing_with_wrong_key_is_refused() {
    let key = test_key();
    let body = test_body("x");
    let envelope = test_envelope(&key, &body);
    let other = SecretKey::from_bytes(&[9u8; 32]);
    assert_eq!(
        sign_envelope(envelope, &other),
        Err(EntryError::SignerMismatch)
    );
}

#[test]
fn missing_or_extra_signature_bytes_are_refused() {
    let key = test_key();
    let body = test_body("x");
    let wire = sign_envelope(test_envelope(&key, &body), &key)
        .unwrap()
        .to_bytes();
    let short = &wire[..wire.len() - 1];
    assert_eq!(open_envelope(short), Err(EntryError::BadSignatureLength));
    let mut long = wire.clone();
    long.push(0);
    assert_eq!(open_envelope(&long), Err(EntryError::BadSignatureLength));
}

#[test]
fn envelope_rules() {
    let key = test_key();
    let body = test_body("x");
    let good = test_envelope(&key, &body);
    let parent = Id::hash_of(b"parent");

    let mut e = good.clone();
    e.version = 2;
    assert_eq!(e.check(), Err(EntryError::UnknownVersion));

    let mut e = good.clone();
    e.alg = 2;
    assert_eq!(e.check(), Err(EntryError::UnknownSigAlg));

    for name in [
        "",
        "Post.create",
        "post create",
        "post-create",
        &"a".repeat(65),
    ] {
        let mut e = good.clone();
        e.entry_type = name.to_string();
        assert_eq!(e.check(), Err(EntryError::BadType), "{name:?}");
    }

    let mut e = good.clone();
    e.seq = 1;
    assert_eq!(e.check(), Err(EntryError::BadSequence));

    let mut e = good.clone();
    e.prev = Some(parent);
    assert_eq!(e.check(), Err(EntryError::BadSequence));

    let mut e = good.clone();
    e.seq = 1;
    e.prev = Some(parent);
    assert_eq!(e.check(), Ok(()));

    let mut e = good.clone();
    e.parents = (0..17u8).map(|i| Id::hash_of(&[i])).collect();
    assert_eq!(e.check(), Err(EntryError::TooManyParents));

    let mut e = good.clone();
    e.parents = (0..16u8).map(|i| Id::hash_of(&[i])).collect();
    assert_eq!(e.check(), Ok(()));

    let mut e = good;
    e.parents = vec![parent, parent];
    assert_eq!(e.check(), Err(EntryError::DuplicateParent));
}

/// Sign raw envelope bytes we built by hand, to test the decoder path.
fn sign_raw(key: &SecretKey, bytes: &[u8]) -> Vec<u8> {
    let mut wire = bytes.to_vec();
    wire.extend_from_slice(key.sign_entry_id(&Id::hash_of(bytes)).as_bytes());
    wire
}

fn envelope_map_with(change: impl Fn(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    let key = test_key();
    let body = test_body("x");
    let Value::Map(mut pairs) = test_envelope(&key, &body).to_value() else {
        panic!("envelope is not a map");
    };
    change(&mut pairs);
    cbor::encode(&Value::Map(pairs)).unwrap()
}

#[test]
fn unknown_envelope_field_is_refused() {
    let bytes = envelope_map_with(|pairs| pairs.push((Value::Uint(99), Value::Uint(0))));
    let wire = sign_raw(&test_key(), &bytes);
    assert_eq!(open_envelope(&wire), Err(EntryError::UnknownField(99)));
}

#[test]
fn missing_envelope_field_is_refused() {
    let bytes = envelope_map_with(|pairs| pairs.retain(|(k, _)| *k != Value::Uint(0)));
    let wire = sign_raw(&test_key(), &bytes);
    assert_eq!(
        open_envelope(&wire),
        Err(EntryError::MissingField(envelope_key::V))
    );
}

#[test]
fn wrong_field_type_is_refused() {
    let bytes = envelope_map_with(|pairs| {
        for (k, v) in pairs.iter_mut() {
            if *k == Value::Uint(envelope_key::TS) {
                *v = Value::Text("now".to_string());
            }
        }
    });
    let wire = sign_raw(&test_key(), &bytes);
    assert_eq!(
        open_envelope(&wire),
        Err(EntryError::WrongType(envelope_key::TS))
    );
}

#[test]
fn non_canonical_envelope_is_refused_even_when_signed() {
    let key = test_key();
    let body = test_body("x");
    let good = test_envelope(&key, &body).encode().unwrap();
    // Rewrite the map head 0xae (14 pairs) as the longer form 0xb8 0x0e.
    assert_eq!(good[0], 0xae);
    let mut bad = vec![0xb8, 0x0e];
    bad.extend_from_slice(&good[1..]);
    let wire = sign_raw(&key, &bad);
    assert_eq!(
        open_envelope(&wire),
        Err(EntryError::Cbor(CborError::NotShortest))
    );
}

#[test]
fn float_in_body_is_refused() {
    let body = test_body("x");
    let mut bytes = body.encode().unwrap();
    // Swap the content map {0: "x"} for {0: 1.0} written as a half float.
    let tail = [0xa1, 0x00, 0x61, b'x'];
    let start = bytes.len() - tail.len();
    assert_eq!(&bytes[start..], &tail);
    bytes.truncate(start);
    bytes.extend_from_slice(&[0xa1, 0x00, 0xf9, 0x3c, 0x00]);
    assert_eq!(
        Body::decode(&bytes),
        Err(EntryError::Cbor(CborError::Float))
    );
}

#[test]
fn body_content_must_be_a_map() {
    let body = Body {
        nonce: [0; 16],
        content: Value::Text("not a map".to_string()),
    };
    assert_eq!(body.encode(), Err(EntryError::ContentNotAMap));
}

#[test]
fn unknown_body_content_fields_are_kept() {
    let body = Body {
        nonce: [1; 16],
        content: Value::Map(vec![
            (Value::Uint(0), Value::Text("hi".to_string())),
            (Value::Uint(500), Value::Bool(true)),
        ]),
    };
    let bytes = body.encode().unwrap();
    assert_eq!(Body::decode(&bytes).unwrap(), body);
}

#[test]
fn oversized_signed_envelope_is_refused() {
    let big = vec![0u8; 64 * 1024 + 65];
    assert_eq!(open_envelope(&big), Err(EntryError::TooLarge));
}
