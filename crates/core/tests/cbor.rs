// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{data_lines, from_hex};
use journal_core::CborError;
use journal_core::cbor::{Value, decode, encode};

const GOOD: &str = include_str!("../../../tests/vectors/cbor_good.txt");
const BAD: &str = include_str!("../../../tests/vectors/cbor_bad.txt");

#[test]
fn good_vectors_round_trip() {
    for line in data_lines(GOOD) {
        let bytes = from_hex(line);
        let value = decode(&bytes).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(encode(&value).unwrap(), bytes, "{line}");
    }
}

#[test]
fn bad_vectors_are_refused() {
    for line in data_lines(BAD) {
        let (hex, want) = line.split_once(' ').unwrap();
        let got = decode(&from_hex(hex)).expect_err(line);
        assert_eq!(format!("{got:?}"), want.trim(), "{line}");
    }
}

#[test]
fn known_values_decode() {
    let cases = [
        ("00", Value::Uint(0)),
        ("1b000000e8d4a51000", Value::Uint(1_000_000_000_000)),
        ("3903e7", Value::Neg(999)),
        ("6449455446", Value::Text("IETF".to_string())),
        ("4401020304", Value::Bytes(vec![1, 2, 3, 4])),
        ("f6", Value::Null),
        (
            "a201020304",
            Value::Map(vec![
                (Value::Uint(1), Value::Uint(2)),
                (Value::Uint(3), Value::Uint(4)),
            ]),
        ),
    ];
    for (hex, want) in cases {
        assert_eq!(decode(&from_hex(hex)).unwrap(), want, "{hex}");
    }
}

#[test]
fn empty_input_is_truncated() {
    assert_eq!(decode(&[]), Err(CborError::Truncated));
}

#[test]
fn oversized_input_is_refused_unread() {
    let big = vec![0u8; 64 * 1024 + 1];
    assert_eq!(decode(&big), Err(CborError::TooLarge));
}

#[test]
fn encoder_sorts_map_keys() {
    let value = Value::Map(vec![
        (Value::Text("a".to_string()), Value::Uint(0)),
        (Value::Uint(1), Value::Uint(0)),
    ]);
    assert_eq!(encode(&value).unwrap(), from_hex("a20100616100"));
}

#[test]
fn encoder_refuses_duplicate_keys() {
    let value = Value::Map(vec![
        (Value::Uint(1), Value::Uint(2)),
        (Value::Uint(1), Value::Uint(3)),
    ]);
    assert_eq!(encode(&value), Err(CborError::DuplicateKey));
}

#[test]
fn encoder_uses_shortest_form_at_every_boundary() {
    let cases: [(u64, &str); 8] = [
        (23, "17"),
        (24, "1818"),
        (255, "18ff"),
        (256, "190100"),
        (65535, "19ffff"),
        (65536, "1a00010000"),
        (u64::from(u32::MAX), "1affffffff"),
        (u64::from(u32::MAX) + 1, "1b0000000100000000"),
    ];
    for (n, hex) in cases {
        let bytes = encode(&Value::Uint(n)).unwrap();
        assert_eq!(bytes, from_hex(hex), "{n}");
        assert_eq!(decode(&bytes).unwrap(), Value::Uint(n));
    }
}
