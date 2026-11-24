// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{alice_and_bob, id_in, journal};
use journal_daemon::journals;

#[test]
fn a_fork_keeps_the_posts_and_members() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let printed = journal(&two.bob, &["RC", "fork", "RC2"]).unwrap();
    assert!(printed.contains("Forked into 'RC2'"), "{printed}");
    let list = journal(&two.bob, &["RC2", "list"]).unwrap();
    assert!(list.contains("Quad build"), "{list}");
    let members = journal(&two.bob, &["RC2", "members"]).unwrap();
    assert_eq!(members.lines().count(), 2, "{members}");
    assert!(members.contains("admin  (you)"), "Bob runs the fork");
    assert!(
        members.lines().any(|l| l.ends_with("  member")),
        "Alice is a plain member there: {members}"
    );
}

#[test]
fn you_can_keep_writing_and_edit_your_old_posts() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.alice, &["RC", "fork", "RC2"]).unwrap();
    let edit = &["RC2", "edit", &two.post, "--text", "Motors: 2306"];
    journal(&two.alice, edit).unwrap();
    let new = &["RC2", "post", "General", "Field day", "--text", "Sunday"];
    let post = id_in(&journal(&two.alice, new).unwrap());
    let shown = journal(&two.alice, &["RC2", "show", &two.post]).unwrap();
    assert!(shown.contains("2306"), "{shown}");
    let list = journal(&two.alice, &["RC2", "list"]).unwrap();
    assert!(list.contains("Field day"), "{list}");
    // The parent didn't change.
    let old = journal(&two.alice, &["RC", "show", &two.post]).unwrap();
    assert!(old.contains("2207") && !old.contains("2306"), "{old}");
    let parent_list = journal(&two.alice, &["RC", "list"]).unwrap();
    assert!(!parent_list.contains("Field day"));
    assert!(!post.is_empty());
}

#[test]
fn the_parents_later_posts_stay_out() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.alice, &["RC", "fork", "RC2"]).unwrap();
    let later = &["RC", "post", "General", "After the split", "--text", "Hi"];
    journal(&two.alice, later).unwrap();
    let list = journal(&two.alice, &["RC2", "list"]).unwrap();
    assert!(!list.contains("After the split"), "{list}");
}

#[test]
fn a_fork_can_be_made_private() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.alice, &["RC", "fork", "Open"]).unwrap();
    journal(&two.alice, &["RC", "fork", "Closed", "--private"]).unwrap();
    let open = journals::open(&two.alice_home, "Open").unwrap();
    assert!(!open.store.is_private());
    drop(open);
    let closed = journals::open(&two.alice_home, "Closed").unwrap();
    assert!(closed.store.is_private());
}
