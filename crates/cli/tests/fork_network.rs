// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Joining a fork over the network, with real `journal` programs.

mod server;

use std::path::Path;
use std::process::Command;

use server::{serve, stop};

fn run(home: &Path, words: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(home)
        .args(words)
        .output()
        .unwrap();
    let said = String::from_utf8(output.stdout).unwrap();
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "journal {words:?} failed: {error}");
    said
}

fn run_failing(home: &Path, words: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(home)
        .args(words)
        .output()
        .unwrap();
    assert!(!output.status.success(), "journal {words:?} worked");
    String::from_utf8(output.stderr).unwrap()
}

/// Alice founds Club and Bob joins it over the network. Then Alice forks
/// it into Club2 and posts there. Returns Club2's link.
fn club_and_fork(dir: &tempfile::TempDir, private: bool) -> String {
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    run(&alice, &["init"]);
    run(&bob, &["init"]);
    let mut create = vec!["create", "Club"];
    if private {
        create.push("--private");
    }
    run(&alice, &create);
    run(
        &alice,
        &["Club", "post", "General", "Welcome", "--text", "hello all"],
    );
    let invite = run(&alice, &["Club", "invite"]);
    let link = invite.lines().last().unwrap().to_string();
    let (server, peer) = serve(&alice);
    run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    let forked = run(&alice, &["Club", "fork", "Club2"]);
    assert!(forked.contains("Club2 link"), "{forked}");
    run(
        &alice,
        &[
            "Club2",
            "post",
            "General",
            "Fork news",
            "--text",
            "new home",
        ],
    );
    let said = run(&alice, &["Club2", "link"]);
    let link = said.lines().last().unwrap().to_string();
    assert!(link.contains("&from="), "{link}");
    assert!(!link.contains("invite="), "{link}");
    link
}

fn bob_joins_the_fork(private: bool) {
    let dir = tempfile::tempdir().unwrap();
    let link = club_and_fork(&dir, private);
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");

    let (server, peer) = serve(&alice);
    let joined = run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    assert!(joined.contains("Joined"), "{joined}");
    assert!(!joined.contains("hasn't counted"), "{joined}");
    let list = run(&bob, &["Club2", "list"]);
    assert!(list.contains("Fork news"), "{list}");
    assert!(list.contains("Welcome"), "inherited: {list}");
    let members = run(&bob, &["Club2", "members"]);
    assert!(members.contains("(you)"), "{members}");
    // Bob writes in the fork with the identity he has in Club.
    run(
        &bob,
        &["Club2", "post", "General", "Bob is here", "--text", "hi"],
    );
}

#[test]
fn a_member_joins_a_public_fork_with_no_invite() {
    bob_joins_the_fork(false);
}

#[test]
fn a_member_joins_a_private_fork_with_no_invite() {
    bob_joins_the_fork(true);
}

#[test]
fn joining_a_fork_needs_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let link = club_and_fork(&dir, false);
    let alice = dir.path().join("alice");
    let carol = dir.path().join("carol");
    run(&carol, &["init"]);

    let (server, peer) = serve(&alice);
    let said = run_failing(&carol, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);
    assert!(said.contains("journal it came from"), "{said}");
    assert!(!carol.join("journals").exists() || run(&carol, &["journals"]).contains("No journals"));
}

/// Dave was never in Club. Alice invites him to `fork`; he joins it over
/// the network and gets the inherited history from her.
fn dave_joins_by_invite(dir: &tempfile::TempDir, fork: &str) {
    let alice = dir.path().join("alice");
    let dave = dir.path().join("dave");
    run(&dave, &["init"]);
    let invite = run(&alice, &[fork, "invite"]);
    let link = invite.lines().last().unwrap().to_string();

    let (server, peer) = serve(&alice);
    let joined = run(&dave, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    assert!(joined.contains("Joined"), "{joined}");
    assert!(!joined.contains("hasn't counted"), "{joined}");
    let list = run(&dave, &[fork, "list"]);
    assert!(list.contains("Welcome"), "inherited: {list}");
    assert!(list.contains("Fork news"), "{list}");
    assert!(
        !run(&dave, &["journals"]).contains("  Club  ("),
        "Dave never got Club itself"
    );
    run(
        &dave,
        &[
            fork,
            "post",
            "General",
            "Dave says hi",
            "--text",
            "new here",
        ],
    );
}

#[test]
fn a_newcomer_joins_a_fork_by_invite() {
    let dir = tempfile::tempdir().unwrap();
    club_and_fork(&dir, false);
    dave_joins_by_invite(&dir, "Club2");
}

#[test]
fn a_newcomer_joins_a_private_fork_of_a_fork() {
    let dir = tempfile::tempdir().unwrap();
    club_and_fork(&dir, true);
    let alice = dir.path().join("alice");
    run(&alice, &["Club2", "fork", "Club3"]);
    run(
        &alice,
        &["Club3", "post", "General", "Third home", "--text", "again"],
    );
    dave_joins_by_invite(&dir, "Club3");
    let list = run(&dir.path().join("dave"), &["Club3", "list"]);
    assert!(list.contains("Third home"), "{list}");
}
