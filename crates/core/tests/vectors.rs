// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{from_hex, lookup, named_values, test_body, test_envelope, to_hex};
use journal_core::cbor::Value;
use journal_core::registry::{ID_INCEPTION, JOURNAL_GENESIS};
use journal_core::{Body, Id, SecretKey, SignedEnvelope, check_body, open_envelope, sign_envelope};

const CRYPTO: &str = include_str!("../../../tests/vectors/crypto.txt");
const ENTRIES: &str = include_str!("../../../tests/vectors/entries.txt");

#[test]
fn blake3_known_answers() {
    let values = named_values(CRYPTO);
    let empty = Id::hash_of(b"");
    assert_eq!(to_hex(empty.digest()), lookup(&values, "blake3_empty"));
    let abc = Id::hash_of(b"abc");
    assert_eq!(to_hex(abc.digest()), lookup(&values, "blake3_abc"));
}

#[test]
fn ed25519_public_key_from_secret() {
    let values = named_values(CRYPTO);
    let seed: [u8; 32] = from_hex(lookup(&values, "ed25519_secret"))
        .try_into()
        .unwrap();
    let public = SecretKey::from_bytes(&seed).public_key();
    assert_eq!(to_hex(public.as_bytes()), lookup(&values, "ed25519_public"));
}

/// Rebuild each entry from its inputs. Every byte must match the file.
#[test]
fn entry_vectors_match() {
    let values = named_values(ENTRIES);
    let seed: [u8; 32] = from_hex(lookup(&values, "seed")).try_into().unwrap();
    let key = SecretKey::from_bytes(&seed);
    let mut prev = None;
    for n in 1..=2 {
        let name = |field: &str| format!("entry{n}.{field}");
        let body = test_body(lookup(&values, &name("text")));
        let mut envelope = test_envelope(&key, &body);
        if let Some(prev_id) = prev {
            envelope.seq = 1;
            envelope.prev = Some(prev_id);
            envelope.parents = vec![prev_id];
        }
        let body_bytes = body.encode().unwrap();
        let signed = sign_envelope(envelope, &key).unwrap();

        assert_eq!(to_hex(&body_bytes), lookup(&values, &name("body")));
        assert_eq!(
            to_hex(signed.envelope_bytes()),
            lookup(&values, &name("envelope"))
        );
        assert_eq!(to_hex(&signed.id.to_bytes()), lookup(&values, &name("id")));
        assert_eq!(to_hex(&signed.to_bytes()), lookup(&values, &name("signed")));

        let opened = open_envelope(&from_hex(lookup(&values, &name("signed")))).unwrap();
        assert_eq!(opened, signed);
        check_body(&opened.envelope, &body_bytes).unwrap();
        prev = Some(signed.id);
    }
}

/// Prints entries.txt. Only run this on purpose, when the format changes:
/// cargo test -p journal-core --test vectors print_entry_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_entry_vectors() {
    let seed = [7u8; 32];
    let key = SecretKey::from_bytes(&seed);
    println!("seed = {}", to_hex(&seed));
    let mut prev = None;
    for (n, text) in [(1, "Hello, journal!"), (2, "Second entry.")] {
        let body = test_body(text);
        let mut envelope = test_envelope(&key, &body);
        if let Some(prev_id) = prev {
            envelope.seq = 1;
            envelope.prev = Some(prev_id);
            envelope.parents = vec![prev_id];
        }
        let signed = sign_envelope(envelope, &key).unwrap();
        println!("entry{n}.text = {text}");
        println!("entry{n}.body = {}", to_hex(&body.encode().unwrap()));
        println!("entry{n}.envelope = {}", to_hex(signed.envelope_bytes()));
        println!("entry{n}.id = {}", to_hex(&signed.id.to_bytes()));
        println!("entry{n}.signed = {}", to_hex(&signed.to_bytes()));
        prev = Some(signed.id);
    }
}

const FIRST_ENTRIES: &str = include_str!("../../../tests/vectors/first_entries.txt");

/// An inception (no log, no author), then a genesis by that identity (no log).
fn first_entry_envelopes(key: &SecretKey) -> Vec<(&'static str, Body, SignedEnvelope)> {
    let inception_body = test_body("inception");
    let mut inception = test_envelope(key, &inception_body);
    inception.entry_type = ID_INCEPTION.to_string();
    inception.log = None;
    inception.author = None;
    let inception = sign_envelope(inception, key).unwrap();

    let genesis_body = test_body("genesis");
    let mut genesis = test_envelope(key, &genesis_body);
    genesis.entry_type = JOURNAL_GENESIS.to_string();
    genesis.log = None;
    genesis.author = Some(inception.id);
    let genesis = sign_envelope(genesis, key).unwrap();

    vec![
        ("inception", inception_body, inception),
        ("genesis", genesis_body, genesis),
    ]
}

/// A star: an entry with facts but no body.
fn star_envelope(key: &SecretKey, post: Id) -> SignedEnvelope {
    let mut star = test_envelope(key, &test_body("unused"));
    star.entry_type = "star.set".to_string();
    star.facts = Value::Map(vec![
        (Value::Uint(0), Value::Bytes(post.to_bytes().to_vec())),
        (Value::Uint(1), Value::Bool(true)),
    ]);
    star.body_hash = None;
    star.body_len = 0;
    sign_envelope(star, key).unwrap()
}

#[test]
fn first_entry_vectors_match() {
    let values = named_values(FIRST_ENTRIES);
    let seed: [u8; 32] = from_hex(lookup(&values, "seed")).try_into().unwrap();
    let key = SecretKey::from_bytes(&seed);
    for (name, body, signed) in first_entry_envelopes(&key) {
        let field = |f: &str| format!("{name}.{f}");
        let body_bytes = body.encode().unwrap();
        assert_eq!(to_hex(&body_bytes), lookup(&values, &field("body")));
        assert_eq!(
            to_hex(signed.envelope_bytes()),
            lookup(&values, &field("envelope"))
        );
        assert_eq!(to_hex(&signed.id.to_bytes()), lookup(&values, &field("id")));
        assert_eq!(
            to_hex(&signed.to_bytes()),
            lookup(&values, &field("signed"))
        );

        let opened = open_envelope(&from_hex(lookup(&values, &field("signed")))).unwrap();
        assert_eq!(opened, signed);
        check_body(&opened.envelope, &body_bytes).unwrap();
    }
}

#[test]
fn star_vector_matches() {
    let values = named_values(FIRST_ENTRIES);
    let seed: [u8; 32] = from_hex(lookup(&values, "seed")).try_into().unwrap();
    let key = SecretKey::from_bytes(&seed);
    let star = star_envelope(&key, Id::hash_of(b"a post"));
    assert_eq!(
        to_hex(star.envelope_bytes()),
        lookup(&values, "star.envelope")
    );
    assert_eq!(to_hex(&star.id.to_bytes()), lookup(&values, "star.id"));
    assert_eq!(to_hex(&star.to_bytes()), lookup(&values, "star.signed"));
    let opened = open_envelope(&from_hex(lookup(&values, "star.signed"))).unwrap();
    assert_eq!(opened, star);
}

/// Prints first_entries.txt. Only run this on purpose, when the format changes:
/// cargo test -p journal-core --test vectors print_first_entry_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_first_entry_vectors() {
    let seed = [7u8; 32];
    let key = SecretKey::from_bytes(&seed);
    println!("seed = {}", to_hex(&seed));
    for (name, body, signed) in first_entry_envelopes(&key) {
        println!("{name}.body = {}", to_hex(&body.encode().unwrap()));
        println!("{name}.envelope = {}", to_hex(signed.envelope_bytes()));
        println!("{name}.id = {}", to_hex(&signed.id.to_bytes()));
        println!("{name}.signed = {}", to_hex(&signed.to_bytes()));
    }
    let star = star_envelope(&key, Id::hash_of(b"a post"));
    println!("star.envelope = {}", to_hex(star.envelope_bytes()));
    println!("star.id = {}", to_hex(&star.id.to_bytes()));
    println!("star.signed = {}", to_hex(&star.to_bytes()));
}
