// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Founding a journal from the wizard (SPEC §6.8).

use journal_core::Seed;
use journal_core::journal::{Admission, Visibility};
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::mutes::Muted;
use journal_daemon::{DaemonError, Home, journals, read};

fn home() -> (tempfile::TempDir, Home) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    (dir, home)
}

fn plan() -> Plan {
    Plan {
        name: "  RC Club ".to_string(),
        description: "Small drones.".to_string(),
        template: Template::Classic,
        private: false,
        admission: Admission::Invite,
        probation: Probation::Standard,
    }
}

#[test]
fn a_classic_journal_has_its_topics_and_rules() {
    let (_dir, home) = home();
    let seed = Seed::from_bytes([3; 32]);
    let open = found(&home, &seed, &plan()).unwrap();
    let titles: Vec<String> = read::topics(&open.store)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, ["Admin", "General"]);
    let list = read::posts(
        &open.store,
        None,
        read::Sort::LatestActivity,
        0,
        &Muted::default(),
        u64::MAX,
    )
    .unwrap();
    let rules = &list.pinned[0];
    assert_eq!((rules.title.as_str(), rules.locked), ("Rules", true));
    let knobs = open.store.state().genesis_knobs;
    assert_eq!(knobs.admission, Admission::Invite);
    assert_eq!(knobs.probation_posts, 3);
    assert_eq!(knobs.visibility, Visibility::Public);
    let listed = journals::list(&home).unwrap();
    assert_eq!(listed[0].name, "RC Club", "spaces at the ends are dropped");
}

#[test]
fn a_blank_private_strict_journal() {
    let (_dir, home) = home();
    let seed = Seed::from_bytes([3; 32]);
    let mut choices = plan();
    choices.template = Template::Blank;
    choices.private = true;
    choices.admission = Admission::Approval;
    choices.probation = Probation::Strict;
    let open = found(&home, &seed, &choices).unwrap();
    assert!(read::topics(&open.store).unwrap().is_empty());
    let knobs = open.store.state().genesis_knobs;
    assert_eq!(knobs.visibility, Visibility::Private);
    assert_eq!(
        (knobs.admission, knobs.probation_posts),
        (Admission::Approval, 10)
    );
}

#[test]
fn a_private_journal_cannot_be_open_to_anyone() {
    let (_dir, home) = home();
    let seed = Seed::from_bytes([3; 32]);
    let mut choices = plan();
    choices.private = true;
    choices.admission = Admission::Open;
    let result = found(&home, &seed, &choices);
    assert!(matches!(result, Err(DaemonError::OpenAndPrivate)));
    assert!(
        journals::list(&home).unwrap().is_empty(),
        "nothing was made"
    );
}

#[test]
fn each_journal_gets_a_fresh_identity() {
    let (_dir, home) = home();
    let seed = Seed::from_bytes([3; 32]);
    let first = found(&home, &seed, &plan()).unwrap().me.id;
    let mut second_plan = plan();
    second_plan.name = "Another".to_string();
    let second = found(&home, &seed, &second_plan).unwrap().me.id;
    assert_ne!(
        first, second,
        "journals can't be linked by identity (SPEC §4.9)"
    );
}
