// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{Two, alice_and_bob, id_in, journal, usb};
use journal_daemon::journals;

/// Bob comments on Alice's post; Alice imports it and approves it, since
/// Bob is on probation. Returns the comment.
fn bob_comments(two: &Two) -> String {
    let words = &["RC", "comment", &two.post, "--text", "Nice motors"];
    let comment = id_in(&journal(&two.bob, words).unwrap());
    journal(&two.bob, &["RC", "export", usb(two)]).unwrap();
    journal(&two.alice, &["import", usb(two)]).unwrap();
    journal(&two.alice, &["RC", "approve", &comment]).unwrap();
    comment
}

/// The new journal's ID, from what `successor` printed.
fn started(printed: &str) -> String {
    let first = printed.lines().next().unwrap();
    first.rsplit(' ').next().unwrap().to_string()
}

#[test]
fn a_successor_carries_the_members_and_recent_posts() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    bob_comments(&two);
    let printed = journal(&two.alice, &["RC", "successor", "RC Vol 2"]).unwrap();
    assert!(printed.contains("Started 'RC Vol 2'"), "{printed}");
    assert!(printed.contains("archive --successor"), "{printed}");

    let list = journal(&two.alice, &["RC Vol 2", "list"]).unwrap();
    assert!(list.contains("Quad build"), "{list}");
    let shown = journal(&two.alice, &["RC Vol 2", "show", &two.post]).unwrap();
    assert!(
        shown.contains("Nice motors"),
        "the comment came too: {shown}"
    );
    let members = journal(&two.alice, &["RC Vol 2", "members"]).unwrap();
    assert_eq!(members.lines().count(), 2, "{members}");
    assert!(members.contains("admin  (you)"), "{members}");

    // Vol. 2 is a journal like any other.
    let post = &[
        "RC Vol 2",
        "post",
        "General",
        "Field day",
        "--text",
        "Sunday",
    ];
    journal(&two.alice, post).unwrap();
    let reply = &["RC Vol 2", "comment", &two.post, "--text", "Still flying"];
    journal(&two.alice, reply).unwrap();
}

#[test]
fn old_posts_can_stay_behind() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let words = &["RC", "successor", "RC Vol 2", "--carry-months", "0"];
    journal(&two.alice, words).unwrap();
    let list = journal(&two.alice, &["RC Vol 2", "list"]).unwrap();
    assert!(!list.contains("Quad build"), "{list}");
    let topics = journal(&two.alice, &["RC Vol 2", "topics"]).unwrap();
    assert!(topics.contains("General"), "topics always come: {topics}");
}

#[test]
fn only_an_admin_starts_a_successor() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let refused = journal(&two.bob, &["RC", "successor", "RC Vol 2"]).unwrap_err();
    assert!(refused.to_string().contains("admin"), "{refused}");
}

#[test]
fn then_the_old_one_is_archived() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let printed = journal(&two.alice, &["RC", "successor", "RC Vol 2"]).unwrap();
    let next = started(&printed);
    journal(&two.alice, &["RC", "archive", "--successor", &next]).unwrap();
    let list = journal(&two.alice, &["RC", "list"]).unwrap();
    assert!(list.contains(&format!("continues in {next}")), "{list}");

    // The admins approved exactly the start Vol. 2 has.
    let old = journals::open(&two.alice_home, "RC").unwrap();
    let vol2 = journals::open(&two.alice_home, &next).unwrap();
    let end = vol2.store.state().snapshot.as_ref().map(|s| s.end);
    let archived = old.store.view().archived.unwrap();
    assert_eq!(archived.snapshot, end);
    assert!(end.is_some());
}
