// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{alice_and_bob, journal};

#[test]
fn the_one_admin_archives_and_names_a_successor() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let started = journal(&two.alice, &["RC", "successor", "RC Vol 2"]).unwrap();
    let next = started.lines().next().unwrap().rsplit(' ').next().unwrap();
    let said = journal(&two.alice, &["RC", "archive", "--successor", next]).unwrap();
    assert!(said.contains("Archived"), "{said}");

    let list = journal(&two.alice, &["RC", "list"]).unwrap();
    assert!(list.contains("read-only"), "{list}");
    assert!(list.contains(&format!("continues in {next}")), "{list}");
    assert!(list.contains("Quad build"), "old posts stay: {list}");

    let post = &["RC", "post", "General", "Too late", "--text", "hi"];
    let refused = journal(&two.alice, post).unwrap_err();
    assert!(refused.to_string().contains("archived"), "{refused}");
    let delete = journal(&two.alice, &["RC", "delete", &two.post]).unwrap_err();
    assert!(delete.to_string().contains("archived"), "{delete}");
    // The successor is not frozen.
    journal(
        &two.alice,
        &["RC Vol 2", "post", "General", "Hello", "--text", "hi"],
    )
    .unwrap();
}

#[test]
fn a_member_cannot_archive() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let refused = journal(&two.bob, &["RC", "archive"]).unwrap_err();
    assert!(refused.to_string().contains("admin"), "{refused}");
    let list = journal(&two.bob, &["RC", "list"]).unwrap();
    assert!(!list.contains("read-only"), "{list}");
}

#[test]
fn a_successor_must_be_an_id() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let refused = journal(&two.alice, &["RC", "archive", "--successor", "nope"]).unwrap_err();
    assert!(refused.to_string().contains("nope"), "{refused}");
}

#[test]
fn a_fork_is_not_a_successor() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let forked = journal(&two.alice, &["RC", "fork", "RC2"]).unwrap();
    let fork = forked.lines().next().unwrap().rsplit(' ').next().unwrap();
    let refused = journal(&two.alice, &["RC", "archive", "--successor", fork]).unwrap_err();
    assert!(refused.to_string().contains("not a successor"), "{refused}");
    let list = journal(&two.alice, &["RC", "list"]).unwrap();
    assert!(!list.contains("read-only"), "not archived: {list}");
}
