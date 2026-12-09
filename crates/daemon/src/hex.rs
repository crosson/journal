//! IDs and keys as hex text, for files and for typing.

use journal_core::Id;
pub use journal_core::hex::{from_hex, to_hex};

/// Hex as a person typed it: spaces around it and capitals are fine.
/// Everything else (files, links, the network) takes one form only.
pub fn from_typed_hex(text: &str) -> Option<Vec<u8>> {
    from_hex(&text.trim().to_ascii_lowercase())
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
    let typed = from_typed_hex(text)?;
    if let Ok(id) = Id::from_bytes(&typed) {
        return Some(id);
    }
    let tag = Id::hash_of(&[]).to_bytes()[0];
    let mut bytes = vec![tag];
    bytes.extend(typed);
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
    fn typed_hex_may_have_capitals_and_spaces() {
        assert_eq!(from_typed_hex(" 0aFf "), Some(vec![0x0a, 0xff]));
        assert_eq!(from_hex(" 0aFf "), None);
        for text in ["+b", "0", "zz", "0x0a", "-1", "é0"] {
            assert_eq!(from_typed_hex(text), None, "{text:?}");
        }
    }

    #[test]
    fn typed_ids_read_in_full_or_hash_only() {
        let id = Id::hash_of(b"x");
        assert_eq!(typed_id(&id_to_hex(&id)), Some(id));
        assert_eq!(
            typed_id(&format!(" {} ", digest_hex(&id).to_uppercase())),
            Some(id)
        );
        assert_eq!(typed_id("abcd"), None);
    }
}
