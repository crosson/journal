//! Pair codes (SPEC §4.4): `jrnl-pair:<journal>?key=<hex>&site=<name>`.

use journal_core::limits::MAX_LABEL_CHARS;
use journal_core::{Id, PublicKey};

use crate::error::DaemonError;
use crate::hex::from_hex;

const PREFIX: &str = "jrnl-pair:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCode {
    pub journal: Id,
    pub key: PublicKey,
    /// What the code claims the site is called. Not checked by anyone.
    pub site: String,
}

/// Read a pair code. Strict: any odd part makes the whole code bad.
pub fn read_pair_code(code: &str) -> Result<PairCode, DaemonError> {
    let rest = code
        .trim()
        .strip_prefix(PREFIX)
        .ok_or(DaemonError::BadPairCode("it doesn't start with jrnl-pair:"))?;
    let (journal, query) = rest
        .split_once('?')
        .ok_or(DaemonError::BadPairCode("the key and site are missing"))?;
    let journal = Id::from_bytes(&lower_hex(journal)?)
        .map_err(|_| DaemonError::BadPairCode("the journal ID is wrong"))?;
    let mut key = None;
    let mut site = None;
    for part in query.split('&') {
        let (name, value) = part
            .split_once('=')
            .ok_or(DaemonError::BadPairCode("a part has no value"))?;
        match name {
            "key" if key.is_none() => key = Some(read_key(value)?),
            "site" if site.is_none() => site = Some(read_site(value)?),
            "key" | "site" => return Err(DaemonError::BadPairCode("a part appears twice")),
            _ => return Err(DaemonError::BadPairCode("it has a part we don't know")),
        }
    }
    Ok(PairCode {
        journal,
        key: key.ok_or(DaemonError::BadPairCode("the key is missing"))?,
        site: site.ok_or(DaemonError::BadPairCode("the site name is missing"))?,
    })
}

/// The ID a key's sigil and name come from: the BLAKE3 hash of the key.
pub fn key_id(key: &PublicKey) -> Id {
    Id::hash_of(key.as_bytes())
}

fn read_key(value: &str) -> Result<PublicKey, DaemonError> {
    PublicKey::from_bytes(&lower_hex(value)?)
        .map_err(|_| DaemonError::BadPairCode("the key is wrong"))
}

fn read_site(value: &str) -> Result<String, DaemonError> {
    let bad = DaemonError::BadPairCode("the site name is wrong");
    let site = percent_decode(value).ok_or(bad)?;
    let count = site.chars().count();
    if count == 0 || count > MAX_LABEL_CHARS || site.chars().any(char::is_control) {
        return Err(DaemonError::BadPairCode("the site name is wrong"));
    }
    Ok(site)
}

/// Hex with lowercase letters only, as the SPEC says.
fn lower_hex(text: &str) -> Result<Vec<u8>, DaemonError> {
    let bad = DaemonError::BadPairCode("a part isn't lowercase hex");
    if text.is_empty() || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(bad);
    }
    from_hex(text).ok_or(bad)
}

/// `%41` → `A`. Other characters stay as they are. None if not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let pair = text.get(i + 1..i + 3)?;
            if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(pair, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hex::{id_to_hex, to_hex};
    use journal_core::SecretKey;

    fn journal() -> Id {
        Id::hash_of(b"a journal")
    }

    fn key() -> PublicKey {
        SecretKey::from_bytes(&[7; 32]).public_key()
    }

    fn code(rest: &str) -> String {
        format!(
            "jrnl-pair:{}?key={}{rest}",
            id_to_hex(&journal()),
            to_hex(key().as_bytes())
        )
    }

    fn reason(text: &str) -> &'static str {
        match read_pair_code(text) {
            Err(DaemonError::BadPairCode(why)) => why,
            other => panic!("expected a bad code, got {other:?}"),
        }
    }

    #[test]
    fn reads_a_good_code() {
        let found = read_pair_code(&code("&site=Cliff%27s%20Mirror")).unwrap();
        assert_eq!(found.journal, journal());
        assert_eq!(found.key, key());
        assert_eq!(found.site, "Cliff's Mirror");
    }

    #[test]
    fn order_and_spaces_around_do_not_matter() {
        let text = format!(
            "  jrnl-pair:{}?site=x&key={}\n",
            id_to_hex(&journal()),
            to_hex(key().as_bytes())
        );
        assert_eq!(read_pair_code(&text).unwrap().site, "x");
    }

    #[test]
    fn site_may_be_plain_unicode() {
        assert_eq!(read_pair_code(&code("&site=café")).unwrap().site, "café");
        let site = "é".repeat(64);
        assert_eq!(
            read_pair_code(&code(&format!("&site={site}")))
                .unwrap()
                .site,
            site
        );
    }

    #[test]
    fn refuses_other_links() {
        let text = code("&site=x").replace("jrnl-pair:", "jrnl:");
        assert_eq!(reason(&text), "it doesn't start with jrnl-pair:");
    }

    #[test]
    fn refuses_missing_parts() {
        assert_eq!(reason(&code("")), "the site name is missing");
        let no_key = format!("jrnl-pair:{}?site=x", id_to_hex(&journal()));
        assert_eq!(reason(&no_key), "the key is missing");
        let nothing = format!("jrnl-pair:{}", id_to_hex(&journal()));
        assert_eq!(reason(&nothing), "the key and site are missing");
        assert_eq!(reason(&code("&site")), "a part has no value");
    }

    #[test]
    fn refuses_repeated_and_unknown_parts() {
        assert_eq!(reason(&code("&site=a&site=b")), "a part appears twice");
        let two_keys = code(&format!("&site=x&key={}", to_hex(key().as_bytes())));
        assert_eq!(reason(&two_keys), "a part appears twice");
        assert_eq!(
            reason(&code("&site=x&peer=ab")),
            "it has a part we don't know"
        );
        assert_eq!(reason(&code("&site=x&")), "a part has no value");
    }

    #[test]
    fn refuses_bad_hex() {
        assert_eq!(
            reason(&code("&site=x").to_uppercase()),
            "it doesn't start with jrnl-pair:"
        );
        let upper_key = code("&site=x").replace(
            &to_hex(key().as_bytes()),
            &to_hex(key().as_bytes()).to_uppercase(),
        );
        assert_eq!(reason(&upper_key), "a part isn't lowercase hex");
        let short_key = code("&site=x").replace(&to_hex(key().as_bytes()), "abcd");
        assert_eq!(reason(&short_key), "the key is wrong");
        let short_journal = code("&site=x").replace(&id_to_hex(&journal()), "abcd");
        assert_eq!(reason(&short_journal), "the journal ID is wrong");
    }

    #[test]
    fn refuses_bad_site_names() {
        let wrong = "the site name is wrong";
        assert_eq!(reason(&code("&site=")), wrong);
        assert_eq!(reason(&code(&format!("&site={}", "a".repeat(65)))), wrong);
        assert_eq!(reason(&code("&site=a%0Ab")), wrong);
        assert_eq!(reason(&code("&site=%ff")), wrong);
        assert_eq!(reason(&code("&site=%4")), wrong);
        assert_eq!(reason(&code("&site=%zz")), wrong);
        assert_eq!(reason(&code("&site=%+4")), wrong);
    }

    #[test]
    fn key_id_is_the_hash_of_the_key() {
        assert_eq!(key_id(&key()), Id::hash_of(key().as_bytes()));
        assert_ne!(
            key_id(&key()),
            key_id(&SecretKey::from_bytes(&[8; 32]).public_key())
        );
    }
}
