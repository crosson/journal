// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Admins make, change, and move topics (SPEC §6.2).

use journal_core::Seed;
use journal_core::journal::{Admission, PostRights};
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::journals::OpenJournal;
use journal_daemon::topics::{TopicChange, create_topic, move_topic, update_topic};
use journal_daemon::{DaemonError, Home, read};

/// A Classic journal: Admin, then General.
fn classic() -> (tempfile::TempDir, OpenJournal) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let plan = Plan {
        name: "RC Club".to_string(),
        description: String::new(),
        template: Template::Classic,
        private: false,
        admission: Admission::Invite,
        probation: Probation::Standard,
    };
    let open = found(&home, &Seed::from_bytes([7; 32]), &plan).unwrap();
    (dir, open)
}

fn titles(open: &OpenJournal) -> Vec<String> {
    read::topics(&open.store)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn a_topic_can_be_renamed_and_described() {
    let (_dir, mut open) = classic();
    let builds = create_topic(&mut open.writer(), "Builds", "", PostRights::Members).unwrap();
    let change = TopicChange {
        title: Some("Quad builds".to_string()),
        description: Some("Show your quads.".to_string()),
        ..TopicChange::default()
    };
    update_topic(&mut open.writer(), &builds, &change).unwrap();
    let topic = read::topics(&open.store)
        .unwrap()
        .into_iter()
        .find(|t| t.id == builds)
        .unwrap();
    assert_eq!(topic.title, "Quad builds");
    assert_eq!(topic.description, "Show your quads.");
}

#[test]
fn rights_and_archiving_change_with_no_words() {
    let (_dir, mut open) = classic();
    let general = read::topics(&open.store).unwrap()[1].id;
    let change = TopicChange {
        post_rights: Some(PostRights::Mods),
        archived: Some(true),
        ..TopicChange::default()
    };
    update_topic(&mut open.writer(), &general, &change).unwrap();
    let topic = &read::topics(&open.store).unwrap()[1];
    assert_eq!((topic.post_rights.as_str(), topic.archived), ("mods", true));
    assert_eq!(topic.title, "General", "the title stays");
}

#[test]
fn an_empty_change_is_refused() {
    let (_dir, mut open) = classic();
    let general = read::topics(&open.store).unwrap()[1].id;
    let result = update_topic(&mut open.writer(), &general, &TopicChange::default());
    assert!(matches!(result, Err(DaemonError::NothingToChange)));
}

#[test]
fn topics_move_up_and_down() {
    let (_dir, mut open) = classic();
    let builds = create_topic(&mut open.writer(), "Builds", "", PostRights::Members).unwrap();
    assert_eq!(titles(&open), ["Admin", "General", "Builds"]);
    move_topic(&mut open.writer(), &builds, true).unwrap();
    assert_eq!(titles(&open), ["Admin", "Builds", "General"]);
    move_topic(&mut open.writer(), &builds, true).unwrap();
    assert_eq!(titles(&open), ["Builds", "Admin", "General"]);
    move_topic(&mut open.writer(), &builds, true).unwrap();
    assert_eq!(
        titles(&open),
        ["Builds", "Admin", "General"],
        "already first"
    );
    move_topic(&mut open.writer(), &builds, false).unwrap();
    assert_eq!(titles(&open), ["Admin", "Builds", "General"]);
}
