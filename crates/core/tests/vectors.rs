// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{from_hex, lookup, named_values, test_body, test_envelope, to_hex};
use journal_core::{Id, SecretKey, check_body, open_envelope, sign_envelope};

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
fn ed25519_public_key_from_seed() {
    let values = named_values(CRYPTO);
    let seed: [u8; 32] = from_hex(lookup(&values, "ed25519_secret"))
        .try_into()
        .unwrap();
    let public = SecretKey::from_seed(&seed).public_key();
    assert_eq!(to_hex(public.as_bytes()), lookup(&values, "ed25519_public"));
}

/// Rebuild each entry from its inputs. Every byte must match the file.
#[test]
fn entry_vectors_match() {
    let values = named_values(ENTRIES);
    let seed: [u8; 32] = from_hex(lookup(&values, "seed")).try_into().unwrap();
    let key = SecretKey::from_seed(&seed);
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
/// cargo test -p journal-core --test vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_entry_vectors() {
    let seed = [7u8; 32];
    let key = SecretKey::from_seed(&seed);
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
