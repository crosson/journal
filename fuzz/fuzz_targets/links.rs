#![no_main]
#![forbid(unsafe_code)]

use journal_daemon::hex::{from_hex, from_typed_hex, id_to_hex, to_hex};
use journal_daemon::links::{Link, MAX_LINK_PEERS, read_link};
use journal_daemon::pair_code::{PairCode, read_pair_code};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    check_hex(text);
    if let Ok(link) = read_link(text) {
        assert!(link.peers.len() <= MAX_LINK_PEERS);
        assert_eq!(read_link(&link_text(&link)).ok(), Some(link));
    }
    if let Ok(code) = read_pair_code(text) {
        assert_eq!(read_pair_code(&pair_text(&code)).ok(), Some(code));
    }
});

/// Hex has one form: what reads back is written exactly the same way.
fn check_hex(text: &str) {
    if let Some(bytes) = from_hex(text) {
        assert_eq!(to_hex(&bytes), text);
    }
    if let Some(bytes) = from_typed_hex(text) {
        assert_eq!(to_hex(&bytes), text.trim().to_ascii_lowercase());
    }
}

fn link_text(link: &Link) -> String {
    let mut text = format!("jrnl:{}?", id_to_hex(&link.journal));
    for peer in &link.peers {
        text.push_str(&format!("peer={}&", to_hex(peer)));
    }
    if let Some(secret) = &link.secret {
        text.push_str(&format!("invite={}&", to_hex(secret)));
    }
    if let Some(entry) = &link.entry {
        text.push_str(&format!("entry={}&", id_to_hex(entry)));
    }
    if let Some(from) = &link.from {
        text.push_str(&format!("from={}&", id_to_hex(from)));
    }
    if let Some(snapshot) = &link.snapshot {
        text.push_str(&format!("snapshot={}&", id_to_hex(snapshot)));
    }
    text
}

fn pair_text(code: &PairCode) -> String {
    let site: String = code
        .site
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!(
        "jrnl-pair:{}?key={}&site={site}",
        id_to_hex(&code.journal),
        to_hex(code.key.as_bytes())
    )
}
