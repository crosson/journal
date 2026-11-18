// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{test_body, test_envelope, test_key};
use journal_core::cbor::{self, Value};
use journal_core::registry::{ID_INCEPTION, JOURNAL_GENESIS, envelope_key};
use journal_core::{EntryError, Envelope, Id, SecretKey, open_envelope, sign_envelope};

fn envelope_of(entry_type: &str, log: Option<Id>, author: Option<Id>) -> Envelope {
    let key = test_key();
    let mut envelope = test_envelope(&key, &test_body("x"));
    envelope.entry_type = entry_type.to_string();
    envelope.log = log;
    envelope.author = author;
    envelope
}

/// Every type and null combination, with the answer we expect.
#[test]
fn null_rules_for_every_combination() {
    let some = Some(Id::hash_of(b"some id"));
    let ok = Ok(());
    let cases = [
        // genesis: log must be null, author must be set
        (JOURNAL_GENESIS, None, some, ok),
        (
            JOURNAL_GENESIS,
            some,
            some,
            Err(EntryError::LogShouldBeNull),
        ),
        (JOURNAL_GENESIS, None, None, Err(EntryError::AuthorIsNull)),
        (
            JOURNAL_GENESIS,
            some,
            None,
            Err(EntryError::LogShouldBeNull),
        ),
        // inception: both must be null
        (ID_INCEPTION, None, None, ok),
        (ID_INCEPTION, some, None, Err(EntryError::LogShouldBeNull)),
        (
            ID_INCEPTION,
            None,
            some,
            Err(EntryError::AuthorShouldBeNull),
        ),
        (ID_INCEPTION, some, some, Err(EntryError::LogShouldBeNull)),
        // any other type: both must be set
        ("post.create", some, some, ok),
        ("post.create", None, some, Err(EntryError::LogIsNull)),
        ("post.create", some, None, Err(EntryError::AuthorIsNull)),
        ("post.create", None, None, Err(EntryError::LogIsNull)),
        ("id.device_cert", some, some, ok),
        ("id.device_cert", None, some, Err(EntryError::LogIsNull)),
        ("id.device_cert", some, None, Err(EntryError::AuthorIsNull)),
        ("x.solved", None, some, Err(EntryError::LogIsNull)),
    ];
    for (entry_type, log, author, want) in cases {
        let envelope = envelope_of(entry_type, log, author);
        assert_eq!(
            envelope.check(),
            want,
            "{entry_type} log={} author={}",
            log.is_some(),
            author.is_some()
        );
    }
}

/// Names that only look like the special types get no special rules.
#[test]
fn lookalike_type_names_need_log_and_author() {
    for name in [
        "journal.genesis2",
        "journal.genesi",
        "id.inception_",
        "id.inceptio",
    ] {
        let envelope = envelope_of(name, None, None);
        assert_eq!(envelope.check(), Err(EntryError::LogIsNull), "{name}");
    }
}

#[test]
fn signing_a_bad_null_is_refused() {
    let key = test_key();
    let envelope = envelope_of("post.create", None, Some(Id::hash_of(b"a")));
    assert_eq!(sign_envelope(envelope, &key), Err(EntryError::LogIsNull));
}

#[test]
fn genesis_round_trips() {
    let key = test_key();
    let envelope = envelope_of(JOURNAL_GENESIS, None, Some(Id::hash_of(b"founder")));
    let signed = sign_envelope(envelope, &key).unwrap();
    let opened = open_envelope(&signed.to_bytes()).unwrap();
    assert_eq!(opened, signed);
    assert_eq!(opened.envelope.log, None);
}

#[test]
fn inception_round_trips() {
    let key = test_key();
    let envelope = envelope_of(ID_INCEPTION, None, None);
    let signed = sign_envelope(envelope, &key).unwrap();
    let opened = open_envelope(&signed.to_bytes()).unwrap();
    assert_eq!(opened, signed);
    assert_eq!(opened.envelope.log, None);
    assert_eq!(opened.envelope.author, None);
}

/// The first entry's hash becomes the ID that later entries use.
#[test]
fn later_entries_use_the_first_entry_hash() {
    let key = test_key();
    let inception = sign_envelope(envelope_of(ID_INCEPTION, None, None), &key).unwrap();
    let identity = inception.id;

    let genesis = envelope_of(JOURNAL_GENESIS, None, Some(identity));
    let genesis = sign_envelope(genesis, &key).unwrap();
    let journal = genesis.id;

    let post = envelope_of("post.create", Some(journal), Some(identity));
    let post = sign_envelope(post, &key).unwrap();
    let opened = open_envelope(&post.to_bytes()).unwrap();
    assert_eq!(opened.envelope.log, Some(journal));
    assert_eq!(opened.envelope.author, Some(identity));
}

/// Sign hand-built envelope bytes, so we test the decoder and not just `check`.
fn sign_raw(key: &SecretKey, bytes: &[u8]) -> Vec<u8> {
    let mut wire = bytes.to_vec();
    wire.extend_from_slice(key.sign_entry_id(&Id::hash_of(bytes)).as_bytes());
    wire
}

fn set_field(envelope: &Envelope, field: u64, value: Value) -> Vec<u8> {
    let Value::Map(mut pairs) = envelope.to_value() else {
        panic!("envelope is not a map");
    };
    for (k, v) in pairs.iter_mut() {
        if *k == Value::Uint(field) {
            *v = value.clone();
        }
    }
    cbor::encode(&Value::Map(pairs)).unwrap()
}

#[test]
fn decoder_refuses_bad_nulls_even_when_signed() {
    let key = test_key();
    let some = Some(Id::hash_of(b"some id"));
    let cases = [
        (
            "post.create",
            some,
            envelope_key::LOG,
            EntryError::LogIsNull,
        ),
        (
            "post.create",
            some,
            envelope_key::AUTHOR,
            EntryError::AuthorIsNull,
        ),
        (
            JOURNAL_GENESIS,
            None,
            envelope_key::AUTHOR,
            EntryError::AuthorIsNull,
        ),
    ];
    for (entry_type, log, field, want) in cases {
        let envelope = envelope_of(entry_type, log, some);
        let bytes = set_field(&envelope, field, Value::Null);
        let wire = sign_raw(&key, &bytes);
        assert_eq!(open_envelope(&wire), Err(want), "{entry_type} {field}");
    }
}

#[test]
fn decoder_refuses_named_log_on_first_entries_even_when_signed() {
    let key = test_key();
    for entry_type in [JOURNAL_GENESIS, ID_INCEPTION] {
        let envelope = envelope_of(entry_type, None, None);
        let log = Value::Bytes(Id::hash_of(b"made up").to_bytes().to_vec());
        let bytes = set_field(&envelope, envelope_key::LOG, log);
        let wire = sign_raw(&key, &bytes);
        assert_eq!(
            open_envelope(&wire),
            Err(EntryError::LogShouldBeNull),
            "{entry_type}"
        );
    }
}

/// Null must be a real CBOR null, not some other "empty" value.
#[test]
fn other_empty_values_are_not_null() {
    let key = test_key();
    let envelope = envelope_of(ID_INCEPTION, None, None);
    let empties = [
        Value::Bytes(Vec::new()),
        Value::Bytes(vec![0; 33]),
        Value::Uint(0),
        Value::Bool(false),
        Value::Text(String::new()),
        Value::Array(Vec::new()),
    ];
    for empty in empties {
        for field in [envelope_key::LOG, envelope_key::AUTHOR] {
            let bytes = set_field(&envelope, field, empty.clone());
            let wire = sign_raw(&key, &bytes);
            assert!(
                open_envelope(&wire).is_err(),
                "field {field} accepted {empty:?}"
            );
        }
    }
}

#[test]
fn missing_log_or_author_is_not_the_same_as_null() {
    let key = test_key();
    let envelope = envelope_of(ID_INCEPTION, None, None);
    for field in [envelope_key::LOG, envelope_key::AUTHOR] {
        let Value::Map(mut pairs) = envelope.to_value() else {
            panic!("envelope is not a map");
        };
        pairs.retain(|(k, _)| *k != Value::Uint(field));
        let bytes = cbor::encode(&Value::Map(pairs)).unwrap();
        let wire = sign_raw(&key, &bytes);
        assert_eq!(open_envelope(&wire), Err(EntryError::MissingField(field)));
    }
}
