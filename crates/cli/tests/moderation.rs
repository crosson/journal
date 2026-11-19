// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{Two, alice_and_bob, id_in, journal, usb};
use journal_cli::CliError;
use journal_cli::read::utc_time;

/// Bob joins and comments; Alice imports it. Returns Bob's comment.
fn bob_comments(two: &Two) -> String {
    let printed = journal(
        &two.bob,
        &["comment", "RC", &two.post, "--text", "Hi from Bob"],
    )
    .unwrap();
    journal(&two.bob, &["export", "RC", usb(two)]).unwrap();
    journal(&two.alice, &["import", usb(two)]).unwrap();
    id_in(&printed)
}

/// Bob sends his copy (with his join) to Alice.
fn bob_to_alice(two: &Two) {
    journal(&two.bob, &["export", "RC", usb(two)]).unwrap();
    journal(&two.alice, &["import", usb(two)]).unwrap();
}

/// Alice sends her copy to Bob.
fn alice_to_bob(two: &Two) {
    journal(&two.alice, &["export", "RC", usb(two)]).unwrap();
    journal(&two.bob, &["import", usb(two)]).unwrap();
}

fn bob_name(two: &Two) -> String {
    let members = journal(&two.alice, &["members", "RC"]).unwrap();
    let line = members.lines().find(|l| !l.contains("(you)")).unwrap();
    line.split_whitespace().nth(1).unwrap().to_string()
}

#[test]
fn approving_lets_a_held_comment_show() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let comment = bob_comments(&two);
    let before = journal(&two.alice, &["show", "RC", &two.post]).unwrap();
    assert!(before.contains("[waiting for a mod to approve]"));
    assert!(!before.contains("Hi from Bob"));

    journal(&two.alice, &["approve", "RC", &comment]).unwrap();
    let after = journal(&two.alice, &["show", "RC", &two.post]).unwrap();
    assert!(after.contains("Hi from Bob"));
}

#[test]
fn a_hide_travels_with_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let comment = bob_comments(&two);
    journal(&two.alice, &["approve", "RC", &comment]).unwrap();
    journal(
        &two.alice,
        &["hide", "RC", &comment, "--reason", "off_topic"],
    )
    .unwrap();
    alice_to_bob(&two);

    let shown = journal(&two.bob, &["show", "RC", &two.post]).unwrap();
    assert!(shown.contains("[hidden by ~"));
    assert!(shown.contains(": off_topic]"));
    assert!(!shown.contains("Hi from Bob"));
    let revealed = journal(&two.bob, &["show", "RC", &two.post, "--reveal"]).unwrap();
    assert!(
        revealed.contains("Hi from Bob"),
        "hidden words stay one click away"
    );

    journal(&two.alice, &["unhide", "RC", &comment]).unwrap();
    let back = journal(&two.alice, &["show", "RC", &two.post]).unwrap();
    assert!(back.contains("Hi from Bob"));
}

#[test]
fn a_prune_removes_words_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let comment = bob_comments(&two);
    journal(&two.alice, &["prune", "RC", &comment, "--reason", "spam"]).unwrap();
    let shown = journal(&two.alice, &["show", "RC", &two.post, "--reveal"]).unwrap();
    assert!(shown.contains("[removed by ~"));
    assert!(!shown.contains("Hi from Bob"), "no reveal for pruned words");
}

#[test]
fn hide_prune_pin_and_lock_need_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    for command in ["hide", "prune", "pin", "lock"] {
        assert!(
            matches!(
                journal(&two.alice, &[command, "RC", &two.post]),
                Err(CliError::Usage(_))
            ),
            "{command}"
        );
    }
    assert!(matches!(
        journal(
            &two.alice,
            &["hide", "RC", &two.post, "--reason", "because"]
        ),
        Err(CliError::Usage(_))
    ));
}

#[test]
fn the_journal_decides_who_may_moderate() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    bob_to_alice(&two);
    let hide = journal(&two.bob, &["hide", "RC", &two.post, "--reason", "spam"]);
    assert!(
        matches!(hide, Err(CliError::Refused(_))),
        "Bob is not a mod"
    );

    journal(&two.alice, &["grant-mod", "RC", &bob_name(&two)]).unwrap();
    alice_to_bob(&two);
    journal(&two.bob, &["pin", "RC", &two.post, "--reason", "rules"]).unwrap();
    let prune = journal(&two.bob, &["prune", "RC", &two.post, "--reason", "spam"]);
    assert!(
        matches!(prune, Err(CliError::Refused(_))),
        "mods can't prune (§6.2)"
    );
}

#[test]
fn pins_and_locks_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(
        &two.alice,
        &[
            "pin",
            "RC",
            &two.post,
            "--reason",
            "rules",
            "--position",
            "2",
        ],
    )
    .unwrap();
    journal(&two.alice, &["lock", "RC", &two.post, "--reason", "rules"]).unwrap();
    let listed = journal(&two.alice, &["list", "RC", "General"]).unwrap();
    assert!(listed.contains("[pinned, locked] Quad build"));
    let locked_out = journal(&two.alice, &["comment", "RC", &two.post, "--text", "late"]);
    assert!(matches!(locked_out, Err(CliError::Refused(_))));

    journal(&two.alice, &["unpin", "RC", &two.post]).unwrap();
    journal(&two.alice, &["unlock", "RC", &two.post]).unwrap();
    let listed = journal(&two.alice, &["list", "RC", "General"]).unwrap();
    assert!(!listed.contains("[pinned") && !listed.contains("locked]"));
    journal(
        &two.alice,
        &["comment", "RC", &two.post, "--text", "back open"],
    )
    .unwrap();
}

#[test]
fn members_shows_roles_and_probation() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    bob_to_alice(&two);
    let members = journal(&two.alice, &["members", "RC"]).unwrap();
    assert!(members.contains("admin  (you)"));
    assert!(members.contains("member, on probation"));

    journal(&two.alice, &["approve", "RC", &bob_name(&two)]).unwrap();
    let members = journal(&two.alice, &["members", "RC"]).unwrap();
    assert!(
        !members.contains("on probation"),
        "approving a member graduates them"
    );
}

#[test]
fn the_mod_log_shows_who_did_what_and_why() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(
        &two.alice,
        &["hide", "RC", &two.post, "--reason", "off_topic"],
    )
    .unwrap();
    alice_to_bob(&two);
    let log = journal(&two.bob, &["modlog", "RC"]).unwrap();
    let hide_line = log.lines().find(|l| l.contains("mod.hide")).unwrap();
    assert!(hide_line.ends_with("off_topic"));
    assert!(hide_line.contains(&two.post[..12]));
    assert!(
        log.contains("mod.pin") && log.contains("mod.lock"),
        "the Rules post"
    );
}

#[test]
fn members_can_be_named_or_typed_by_id() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    bob_to_alice(&two);
    assert!(matches!(
        journal(&two.alice, &["grant-mod", "RC", "~nobody-here"]),
        Err(CliError::NotFound(_))
    ));
    let members = journal(&two.alice, &["members", "RC"]).unwrap();
    let bob_id = members
        .lines()
        .find(|l| !l.contains("(you)"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    journal(&two.alice, &["grant-mod", "RC", &bob_id[..6]]).unwrap();
}

#[test]
fn times_read_as_utc_and_never_from_the_future() {
    assert_eq!(utc_time(0), "1970-01-01 00:00 UTC");
    assert_eq!(utc_time(1_700_000_000_000), "2023-11-14 22:13 UTC");
    assert_eq!(
        utc_time(951_782_400_000),
        "2000-02-29 00:00 UTC",
        "leap day"
    );
    let far = utc_time(u64::MAX);
    assert!(far.starts_with("20"), "clamped to now: {far}");
}
