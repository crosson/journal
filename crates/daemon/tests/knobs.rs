// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! An admin changes the journal's knobs (SPEC §13.4).

use journal_core::Seed;
use journal_core::journal::{Admission, KnobChanges};
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::info::info;
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::knobs::change_knobs;
use journal_daemon::sign::now_ms;
use journal_daemon::{DaemonError, Home};

fn journal(private: bool) -> (tempfile::TempDir, Home, OpenJournal) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let plan = Plan {
        name: "RC Club".to_string(),
        description: String::new(),
        template: Template::Blank,
        private,
        admission: Admission::Invite,
        probation: Probation::Standard,
    };
    let open = found(&home, &Seed::from_bytes([7; 32]), &plan).unwrap();
    (dir, home, open)
}

#[test]
fn an_admin_changes_the_knobs() {
    let (_dir, home, mut open) = journal(false);
    let changes = KnobChanges {
        invite_quota: Some(20),
        probation_posts: Some(0),
        probation_approval: Some(false),
        post_max_bytes: Some(64 * 1024),
        ..KnobChanges::default()
    };
    change_knobs(&mut open.writer(), changes).unwrap();
    let folder = journals::folder_for(&home, &open.store.id());
    let now = info(&open.store, &folder, now_ms()).unwrap();
    assert_eq!(now.invite_quota, 20);
    assert_eq!((now.probation_posts, now.probation_approval), (0, false));
    assert_eq!(now.post_max_bytes, 64 * 1024);
    assert_eq!(now.admission, "invite", "left as it was");
}

#[test]
fn an_empty_change_is_refused() {
    let (_dir, _home, mut open) = journal(false);
    let result = change_knobs(&mut open.writer(), KnobChanges::default());
    assert!(matches!(result, Err(DaemonError::NothingToChange)));
}

#[test]
fn values_past_the_limits_are_refused() {
    let (_dir, _home, mut open) = journal(false);
    for changes in [
        KnobChanges {
            post_max_bytes: Some(64 * 1024 + 1),
            ..KnobChanges::default()
        },
        KnobChanges {
            probation_posts: Some(51),
            ..KnobChanges::default()
        },
    ] {
        assert!(change_knobs(&mut open.writer(), changes).is_err());
    }
}

#[test]
fn a_private_journal_cannot_be_open_to_all() {
    let (_dir, _home, mut open) = journal(true);
    let changes = KnobChanges {
        admission: Some(Admission::Open),
        ..KnobChanges::default()
    };
    assert!(change_knobs(&mut open.writer(), changes).is_err());
}
