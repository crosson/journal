// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Your own settings for one journal: sort, drawers, read marks.

use std::fs;

use journal_core::Id;
use journal_daemon::read::{Sort, StarWindow};
use journal_daemon::settings::{self, MAX_READ_MARKS, Settings};

const NOW: u64 = 1_000_000;

fn id(n: u32) -> Id {
    Id::hash_of(&n.to_be_bytes())
}

#[test]
fn a_new_journal_starts_with_nothing_unread() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = settings::load(dir.path(), NOW).unwrap();
    assert_eq!(fresh.sort, Sort::LatestActivity);
    assert!(!fresh.is_unread(&id(1), NOW - 5), "older activity is read");
    assert!(fresh.is_unread(&id(1), NOW + 5), "newer activity is not");
}

#[test]
fn opening_a_post_marks_it_read_until_it_changes() {
    let mut mine = Settings::fresh(NOW);
    mine.mark_read(&id(1), NOW + 10);
    assert!(!mine.is_unread(&id(1), NOW + 10));
    assert!(mine.is_unread(&id(1), NOW + 11), "a new comment came");
    assert!(mine.is_unread(&id(2), NOW + 10), "other posts are apart");
}

#[test]
fn settings_come_back_as_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut mine = Settings::fresh(NOW);
    mine.sort = Sort::MostStars(StarWindow::Week);
    mine.mark_read(&id(1), NOW + 10);
    mine.set_drawer(&id(2), true);
    mine.set_drawer(&id(3), false);
    settings::save(dir.path(), &mine).unwrap();
    let back = settings::load(dir.path(), NOW + 999).unwrap();
    assert_eq!(back, mine);
    assert_eq!(back.drawer(&id(2)), Some(true));
    assert_eq!(back.drawer(&id(3)), Some(false));
    assert_eq!(back.drawer(&id(4)), None, "never chosen: use the default");
}

#[test]
fn a_damaged_or_huge_file_starts_fresh() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for bad in [
        "{not json".to_string(),
        "{\"sort\":\"sideways\"}".to_string(),
        // Good JSON, even cut short, but too big to read.
        format!(
            "{{\"sort\":\"newest_post\"}}{}",
            " ".repeat(5 * 1024 * 1024)
        ),
    ] {
        fs::write(&path, bad).unwrap();
        assert_eq!(
            settings::load(dir.path(), NOW).unwrap(),
            Settings::fresh(NOW)
        );
    }
}

#[test]
fn missing_fields_take_their_defaults() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("settings.json"),
        "{\"sort\":\"newest_post\"}",
    )
    .unwrap();
    let back = settings::load(dir.path(), NOW).unwrap();
    assert_eq!(back.sort, Sort::NewestPost);
    assert_eq!(back.read_before, 0);
}

#[test]
fn too_many_read_marks_fold_into_the_cutoff() {
    let mut mine = Settings::fresh(0);
    let count = u32::try_from(MAX_READ_MARKS).unwrap() + 3;
    for n in 0..count {
        mine.mark_read(&id(n), u64::from(n) + 1);
    }
    // The three oldest were folded in, so they still look read.
    assert_eq!(mine.read_before, 3);
    for n in 0..count {
        assert!(!mine.is_unread(&id(n), u64::from(n) + 1), "post {n}");
    }
    assert!(mine.is_unread(&id(0), 4), "new activity still shows");
}

#[test]
fn watched_posts_and_seen_notices_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut mine = Settings::fresh(NOW);
    assert_eq!(
        mine.notify,
        journal_daemon::notices::NotifyLevel::RepliesAndMentions
    );
    mine.set_watched(&id(1), true);
    mine.set_watched(&id(2), true);
    mine.set_watched(&id(2), false);
    assert!(mine.is_watched(&id(1)) && !mine.is_watched(&id(2)));
    assert!(mine.is_seen(&id(5), NOW - 1), "from before you came");
    assert!(!mine.is_seen(&id(5), NOW + 1));
    mine.mark_seen(&id(5), NOW + 1);
    assert!(mine.is_seen(&id(5), NOW + 1));
    settings::save(dir.path(), &mine).unwrap();
    let back = settings::load(dir.path(), NOW).unwrap();
    assert_eq!(back.watched(), std::collections::BTreeSet::from([id(1)]));
    assert!(back.is_seen(&id(5), NOW + 1));
}

#[test]
fn too_many_seen_marks_fold_into_a_cutoff() {
    let mut mine = Settings::fresh(0);
    let count = u32::try_from(MAX_READ_MARKS).unwrap() + 2;
    for n in 0..count {
        mine.mark_seen(&id(n), u64::from(n) + 1);
    }
    for n in 0..count {
        assert!(mine.is_seen(&id(n), u64::from(n) + 1), "notice {n}");
    }
    assert!(!mine.is_seen(&id(count + 1), u64::from(count) + 5));
}
