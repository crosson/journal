// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Display names: set with `JOURNAL name`, carried by exports.

mod common;

use common::{alice_and_bob, journal, usb};
use journal_daemon::{Home, journals};
use journal_store::IdentityStore;

fn name_seen_by(home: &Home, journal_name: &str, owner: &Home) -> Option<String> {
    let theirs = journals::open(owner, journal_name).unwrap().me.id;
    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    store.profile(&theirs).unwrap()?.display_name
}

#[test]
fn a_name_travels_with_an_export() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let said = journal(&two.bob, &["RC", "name", "Bob", "--bio", "Hi!"]).unwrap();
    assert!(said.contains("'Bob'"), "{said}");
    journal(&two.bob, &["RC", "export", usb(&two)]).unwrap();
    assert_eq!(name_seen_by(&two.alice_home, "RC", &two.bob_home), None);
    journal(&two.alice, &["import", usb(&two)]).unwrap();
    let seen = name_seen_by(&two.alice_home, "RC", &two.bob_home);
    assert_eq!(seen, Some("Bob".to_string()));
}

#[test]
fn a_bad_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    assert!(journal(&two.bob, &["RC", "name", "  "]).is_err());
    assert_eq!(name_seen_by(&two.bob_home, "RC", &two.bob_home), None);
}
