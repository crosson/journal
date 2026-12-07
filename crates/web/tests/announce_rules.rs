// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Each hand-in that adds a journal entry announces it (SPEC §14.4).
//! Checked by reading the source.

use std::fs;
use std::path::PathBuf;

fn page(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/pages")
        .join(name);
    fs::read_to_string(path).unwrap()
}

/// The body of `pub async fn hand_in` in this page.
fn hand_in_of(text: &str) -> &str {
    let body = text.split("pub async fn hand_in(").nth(1).unwrap();
    body.split("\n}\n").next().unwrap()
}

#[test]
fn hand_ins_that_add_entries_announce_them() {
    for name in ["writing.rs", "signup.rs"] {
        let text = page(name);
        assert!(
            hand_in_of(&text).contains(".announce(&["),
            "{name}'s hand_in does not announce"
        );
    }
}
