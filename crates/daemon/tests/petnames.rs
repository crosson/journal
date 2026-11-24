// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Petnames: your own names for people, unique on this machine.

use std::fs;

use journal_core::Id;
use journal_daemon::Home;
use journal_daemon::petnames::{self, PetnameError, Petnames};

fn id(n: u8) -> Id {
    Id::hash_of(&[n])
}

#[test]
fn a_petname_is_kept_and_can_be_removed() {
    let mut names = Petnames::default();
    names.set(&id(1), "  Dave from the track ").unwrap();
    assert_eq!(names.get(&id(1)), Some("Dave from the track"));
    names.set(&id(1), "Dave").unwrap();
    assert_eq!(names.get(&id(1)), Some("Dave"), "you can rename");
    names.remove(&id(1));
    assert_eq!(names.get(&id(1)), None);
}

#[test]
fn two_people_cannot_share_a_petname() {
    let mut names = Petnames::default();
    names.set(&id(1), "Dave").unwrap();
    assert_eq!(
        names.set(&id(2), " dave"),
        Err(PetnameError::Taken {
            suggestion: "dave (2)".to_string()
        })
    );
    names.set(&id(2), "Dave (2)").unwrap();
    let taken = names.set(&id(3), "Dave");
    let suggestion = "Dave (3)".to_string();
    assert_eq!(taken, Err(PetnameError::Taken { suggestion }));
    names.set(&id(1), "DAVE").unwrap();
    assert_eq!(
        names.get(&id(1)),
        Some("DAVE"),
        "your own name is not taken"
    );
}

#[test]
fn bad_petnames_are_refused() {
    let mut names = Petnames::default();
    for bad in [
        "",
        "   ",
        "a\u{0007}b",
        "zero\u{200B}width",
        &"x".repeat(65),
    ] {
        assert_eq!(names.set(&id(1), bad), Err(PetnameError::Bad), "{bad:?}");
    }
    assert_eq!(names.get(&id(1)), None);
}

#[test]
fn the_first_reply_gives_a_petname_once() {
    let mut names = Petnames::default();
    assert!(names.remember(&id(1), "~lusab-dorif"));
    assert_eq!(names.get(&id(1)), Some("~lusab-dorif"));
    names.set(&id(1), "Lu").unwrap();
    assert!(!names.remember(&id(1), "~lusab-dorif"), "a name is kept");
    assert_eq!(names.get(&id(1)), Some("Lu"));
    names.set(&id(2), "Sam").unwrap();
    assert!(names.remember(&id(3), "Sam"));
    assert_eq!(names.get(&id(3)), Some("Sam (2)"), "made unique");
}

#[test]
fn petnames_come_back_as_saved_and_bad_files_start_empty() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    assert_eq!(petnames::load(&home).unwrap(), Petnames::default());
    let mut names = Petnames::default();
    names.set(&id(1), "Dave").unwrap();
    petnames::save(&home, &names).unwrap();
    assert_eq!(petnames::load(&home).unwrap(), names);
    let path = dir.path().join("petnames.json");
    for bad in [
        "{not json".to_string(),
        // Good JSON with a name in it, even cut short, but too big to read.
        format!(
            "{{\"names\":{{\"{}\":\"Eve\"}}}}{}",
            journal_daemon::hex::id_to_hex(&id(9)),
            " ".repeat(5 * 1024 * 1024)
        ),
    ] {
        fs::write(&path, bad).unwrap();
        assert_eq!(petnames::load(&home).unwrap(), Petnames::default());
    }
}
