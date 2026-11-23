// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Profile words: a display name and bio, checked apart from the log.

use journal_core::Id;
use journal_core::body::{Body, NONCE_LEN};
use journal_core::cbor::Value;
use journal_core::identity::{Profile, ProfileError, read_profile};
use journal_core::registry::profile_words_key::{BIO, DISPLAY_NAME};

fn body(words: Vec<(u64, Value)>) -> Vec<u8> {
    let content = Value::Map(
        words
            .into_iter()
            .map(|(k, v)| (Value::Uint(k), v))
            .collect(),
    );
    Body {
        nonce: [7; NONCE_LEN],
        content,
    }
    .encode()
    .unwrap()
}

fn text(words: &str) -> Value {
    Value::Text(words.to_string())
}

fn read(bytes: &[u8]) -> Result<Profile, ProfileError> {
    read_profile(bytes, &Id::hash_of(bytes))
}

#[test]
fn a_good_profile_reads_back() {
    let bytes = body(vec![
        (DISPLAY_NAME, text("Dave")),
        (BIO, text("Flies quads.\nLikes rain.")),
    ]);
    let profile = read(&bytes).unwrap();
    assert_eq!(profile.display_name.as_deref(), Some("Dave"));
    assert_eq!(profile.bio.as_deref(), Some("Flies quads.\nLikes rain."));
    let empty = read(&body(Vec::new())).unwrap();
    assert_eq!(
        (empty.display_name, empty.bio),
        (None, None),
        "both may be left out"
    );
}

#[test]
fn the_hash_must_match_the_entry() {
    let bytes = body(vec![(DISPLAY_NAME, text("Dave"))]);
    let other = Id::hash_of(b"another body");
    assert_eq!(read_profile(&bytes, &other), Err(ProfileError::WrongHash));
}

#[test]
fn bad_words_are_refused() {
    let bad = [
        vec![(DISPLAY_NAME, text(""))],
        vec![(DISPLAY_NAME, text("two\nlines"))],
        vec![(DISPLAY_NAME, text("zero\u{200B}width"))],
        vec![(DISPLAY_NAME, text(&"x".repeat(65)))],
        vec![(DISPLAY_NAME, Value::Uint(5))],
        vec![(BIO, text(&"x".repeat(501)))],
        vec![(BIO, text("bell\u{0007}"))],
    ];
    for words in bad {
        let bytes = body(words.clone());
        assert_eq!(read(&bytes), Err(ProfileError::BadWords), "{words:?}");
    }
    assert_eq!(read(b"not cbor"), Err(ProfileError::BadWords));
}

#[test]
fn a_huge_body_is_refused_before_reading() {
    let bytes = vec![0u8; 5000];
    assert_eq!(read(&bytes), Err(ProfileError::TooBig));
}
