// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A new volume, archiving the old one, and the link members use to move.

use journal_core::Seed;
use journal_core::journal::Admission;
use journal_daemon::archive::{archive_facts, successor_start};
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::info::{info, volume_of};
use journal_daemon::links::{read_link, volume_link};
use journal_daemon::sign::now_ms;
use journal_daemon::successor::start_successor;
use journal_daemon::write::write_as;
use journal_daemon::{DaemonError, Home, read};

fn plan() -> Plan {
    Plan {
        name: "RC Club".to_string(),
        description: String::new(),
        template: Template::Classic,
        private: false,
        admission: Admission::Invite,
        probation: Probation::Standard,
    }
}

#[test]
fn an_archive_points_members_to_the_new_volume() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let mut old = found(&home, &Seed::from_bytes([7; 32]), &plan()).unwrap();
    assert_eq!(volume_link(&old.store, &[]), None, "not archived");

    let next = start_successor(
        &home,
        &old.store,
        &old.me,
        &old.identities,
        "RC Club Vol 2",
        12,
        now_ms(),
    )
    .unwrap();
    let end = successor_start(&next, old.store.id()).unwrap();
    assert_eq!(
        read::topics(&next).unwrap().len(),
        2,
        "the topics came along"
    );
    let facts = archive_facts(&old.store, Some((next.id(), end))).unwrap();
    write_as(&mut old.writer(), &facts, None).unwrap();

    let peer = [9u8; 32];
    let link = read_link(&volume_link(&old.store, &[peer]).unwrap()).unwrap();
    assert_eq!(link.journal, next.id());
    assert_eq!(link.from, Some(old.store.id()));
    assert_eq!(link.snapshot, Some(end));
    assert_eq!(link.peers, [peer]);
    assert_eq!(link.secret, None, "members need no invite");
}

#[test]
fn a_journal_that_doesnt_continue_this_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let first = found(&home, &seed, &plan()).unwrap();
    let mut other_plan = plan();
    other_plan.name = "Other".to_string();
    let other = found(&home, &seed, &other_plan).unwrap();
    assert!(matches!(
        successor_start(&other.store, first.store.id()),
        Err(DaemonError::NotASuccessor)
    ));
}

#[test]
fn each_new_volume_counts_up() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let first = found(&home, &Seed::from_bytes([7; 32]), &plan()).unwrap();
    assert_eq!(
        volume_of(&first.store).unwrap(),
        1,
        "no word means volume 1"
    );

    let second = start_successor(
        &home,
        &first.store,
        &first.me,
        &first.identities,
        "RC Club",
        12,
        now_ms(),
    )
    .unwrap();
    assert_eq!(volume_of(&second).unwrap(), 2);

    let third = start_successor(
        &home,
        &second,
        &first.me,
        &first.identities,
        "RC Club",
        12,
        now_ms(),
    )
    .unwrap();
    assert_eq!(volume_of(&third).unwrap(), 3);
    let folder = journal_daemon::journals::folder_for(&home, &third.id());
    assert_eq!(info(&third, &folder, now_ms()).unwrap().volume, 3);
}
