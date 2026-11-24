// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Setting your own display name and bio (SPEC §4.7, §13.2).

use journal_core::Seed;
use journal_daemon::{DaemonError, Home, journals, me};
use journal_store::IdentityStore;

fn home_with_journal() -> (tempfile::TempDir, Home, Seed, me::MyIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let open = journals::create(&home, &seed, "Test", false).unwrap();
    (dir, home, seed, open.me)
}

fn name_of(home: &Home, mine: &me::MyIdentity) -> (Option<String>, Option<String>) {
    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let profile = store.profile(&mine.id).unwrap().unwrap();
    (profile.display_name, profile.bio)
}

#[test]
fn you_can_name_yourself_and_rename() {
    let (_dir, home, seed, mine) = home_with_journal();
    me::set_profile(&home, &seed, &mine, Some(" Dave "), Some("Flies quads.")).unwrap();
    assert_eq!(
        name_of(&home, &mine),
        (Some("Dave".to_string()), Some("Flies quads.".to_string()))
    );
    me::set_profile(&home, &seed, &mine, Some("David"), None).unwrap();
    assert_eq!(name_of(&home, &mine), (Some("David".to_string()), None));
}

#[test]
fn a_bad_name_is_refused_and_nothing_is_written() {
    let (_dir, home, seed, mine) = home_with_journal();
    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let before = store.entries(&mine.id).unwrap().len();
    for bad in ["", "two\nlines", &"x".repeat(65)] {
        let result = me::set_profile(&home, &seed, &mine, Some(bad), None);
        assert!(matches!(result, Err(DaemonError::BadProfile)), "{bad:?}");
    }
    assert_eq!(store.entries(&mine.id).unwrap().len(), before);
}

#[test]
fn the_wrong_seed_cannot_sign_your_profile() {
    let (_dir, home, _seed, mine) = home_with_journal();
    let other = Seed::from_bytes([8; 32]);
    let result = me::set_profile(&home, &other, &mine, Some("Mallory"), None);
    assert!(result.is_err());
}
