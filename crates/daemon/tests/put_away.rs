// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Putting journals away and bringing them back (SPEC §12.2).

use journal_core::Seed;
use journal_core::journal::Admission;
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::{DaemonError, Home, put_away};

fn plan(name: &str) -> Plan {
    Plan {
        name: name.to_string(),
        description: String::new(),
        template: Template::Classic,
        private: false,
        admission: Admission::Invite,
        probation: Probation::Standard,
    }
}

fn names(list: Vec<journal_daemon::journals::JournalInfo>) -> Vec<String> {
    list.into_iter().map(|j| j.name).collect()
}

#[test]
fn put_away_leaves_the_list_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let apples = found(&home, &seed, &plan("Apples")).unwrap().store.id();
    found(&home, &seed, &plan("Bikes")).unwrap();
    assert!(put_away::hidden(&home).unwrap().is_empty());

    put_away::put_away(&home, &apples).unwrap();
    assert_eq!(names(put_away::shown(&home).unwrap()), ["Bikes"]);
    assert_eq!(names(put_away::hidden(&home).unwrap()), ["Apples"]);

    put_away::put_away(&home, &apples).unwrap();
    assert_eq!(put_away::ids(&home).unwrap().len(), 1, "no repeats");

    put_away::bring_back(&home, &apples).unwrap();
    assert_eq!(names(put_away::shown(&home).unwrap()), ["Apples", "Bikes"]);
    assert!(put_away::hidden(&home).unwrap().is_empty());
}

#[test]
fn only_a_journal_here_can_be_put_away() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let missing = journal_core::Id::hash_of(b"not here");
    assert!(matches!(
        put_away::put_away(&home, &missing),
        Err(DaemonError::NoSuchJournal(_))
    ));
}

#[test]
fn junk_in_the_list_file_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let apples = found(&home, &seed, &plan("Apples")).unwrap().store.id();
    put_away::put_away(&home, &apples).unwrap();
    let file = dir.path().join("put-away");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("hello\n\n{text}zz\n")).unwrap();
    assert_eq!(names(put_away::hidden(&home).unwrap()), ["Apples"]);
}
