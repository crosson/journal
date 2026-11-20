#![allow(dead_code)]

pub mod forum;
pub mod identity;
pub mod journal;
pub mod same;

use journal_core::cbor::Value;
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{Body, Envelope, Id, SecretKey};

pub fn from_hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd hex length: {text}");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lines with the comment removed, skipping blank lines.
pub fn data_lines(file: &str) -> Vec<&str> {
    file.lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Read "name = value" lines into a lookup function.
pub fn named_values(file: &str) -> Vec<(String, String)> {
    data_lines(file)
        .into_iter()
        .map(|line| {
            let (name, value) = line.split_once('=').unwrap();
            (name.trim().to_string(), value.trim().to_string())
        })
        .collect()
}

pub fn lookup<'a>(values: &'a [(String, String)], name: &str) -> &'a str {
    values
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("missing vector value {name}"))
}

pub fn test_key() -> SecretKey {
    SecretKey::from_bytes(&[7u8; 32])
}

pub fn test_body(text: &str) -> Body {
    Body {
        nonce: [0x42; 16],
        content: Value::Map(vec![(Value::Uint(0), Value::Text(text.to_string()))]),
    }
}

/// A valid first envelope for `key`, pointing at `body`.
pub fn test_envelope(key: &SecretKey, body: &Body) -> Envelope {
    Envelope {
        version: ENVELOPE_V1,
        log: Some(Id::hash_of(b"test journal")),
        entry_type: "post.create".to_string(),
        type_version: 1,
        author: Some(Id::hash_of(b"test author")),
        signer: key.public_key(),
        alg: SIG_ED25519,
        seq: 0,
        prev: None,
        parents: Vec::new(),
        ts: 1_700_000_000_000,
        facts: Value::Map(vec![(Value::Uint(0), Value::Text("fact".to_string()))]),
        body_hash: Some(body.hash().unwrap()),
        body_len: u32::try_from(body.encode().unwrap().len()).unwrap(),
    }
}
