// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A journal's info page.

use journal_core::Seed;
use journal_core::journal::Admission;
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::info::{folder_bytes, info};
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, content, journals, read};

#[test]
fn a_new_journal_says_what_it_is_and_who_runs_it() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let plan = Plan {
        name: "RC Club".to_string(),
        description: "Small drones.".to_string(),
        template: Template::Classic,
        private: true,
        admission: Admission::Invite,
        probation: Probation::Standard,
    };
    let mut open = found(&home, &Seed::from_bytes([7; 32]), &plan).unwrap();
    let topic = read::topics(&open.store).unwrap()[0].id;
    content::post(&mut open.writer(), &topic, "Hello", "First words", &[]).unwrap();
    let folder = journals::folder_for(&home, &open.store.id());

    let found = info(&open.store, &folder, now_ms()).unwrap();
    assert_eq!(found.description, "Small drones.");
    assert_eq!(found.founder, open.me.id);
    assert!(found.started > 0 && found.started <= now_ms());
    assert!(found.private);
    assert_eq!(found.admission, "invite");
    assert_eq!(found.probation_posts, 3);
    assert_eq!(found.members, 1);
    let staff: Vec<_> = found.staff.iter().map(|m| (m.id, m.role)).collect();
    assert_eq!(staff, [(open.me.id, Some("admin"))]);
    // The classic template makes a rules post too.
    assert_eq!((found.posts, found.posts_this_week), (2, 2));
    assert!(found.last_activity.is_some());
    assert!(found.entries >= 3, "genesis, topics, and the post");
    assert!(found.disk_bytes > 0);
    assert_eq!(
        (found.forked_from, found.follows, found.continues_in),
        (None, None, None)
    );
    assert!(!found.archived);
    assert_eq!(
        found.last_admin_activity, found.last_activity,
        "the admin posted last"
    );
}

#[test]
fn a_missing_folder_takes_no_room() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(folder_bytes(&dir.path().join("not here")), 0);
    std::fs::write(dir.path().join("a"), [0u8; 10]).unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("sub").join("b"), [0u8; 5]).unwrap();
    assert_eq!(folder_bytes(dir.path()), 15);
}
