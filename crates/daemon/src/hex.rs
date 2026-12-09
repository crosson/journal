//! IDs and keys as hex text, for files and for typing.

use journal_core::Id;

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hex text back to bytes. None if it isn't clean hex.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    // Hex digits only: Rust's own parser also takes a leading `+`.
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = Vec::new();
    for i in (0..text.len()).step_by(2) {
        bytes.push(u8::from_str_radix(text.get(i..i + 2)?, 16).ok()?);
    }
    Some(bytes)
}

pub fn id_to_hex(id: &Id) -> String {
    to_hex(&id.to_bytes())
}

pub fn id_from_hex(text: &str) -> Option<Id> {
    Id::from_bytes(&from_hex(text)?).ok()
}

/// An ID as people type it: the hash part only (as `digest_hex` shows
/// it), or in full.
pub fn typed_id(text: &str) -> Option<Id> {
    if let Some(id) = id_from_hex(text) {
        return Some(id);
    }
    let tag = Id::hash_of(&[]).to_bytes()[0];
    let mut bytes = vec![tag];
    bytes.extend(from_hex(text)?);
    Id::from_bytes(&bytes).ok()
}

/// The hash part of an ID as hex, without the hash-type byte every ID
/// starts with. This is what people see and type.
pub fn digest_hex(id: &Id) -> String {
    to_hex(id.digest())
}

/// The first 12 hex digits of the hash: enough to type it back.
pub fn short(id: &Id) -> String {
    digest_hex(id).chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hex_either_case() {
        assert_eq!(from_hex(" 0aFf "), Some(vec![0x0a, 0xff]));
        assert_eq!(from_hex(""), Some(vec![]));
    }

    #[test]
    fn refuses_what_is_not_hex() {
        for text in ["+b", "+b+b", "0", "zz", "0x0a", "-1", "é0"] {
            assert_eq!(from_hex(text), None, "{text:?}");
        }
    }
}
