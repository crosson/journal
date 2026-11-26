// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Joining a successor over the network, with real `journal` programs.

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

/// Alice founds Club and Bob joins it over the network. Then Alice starts
/// Vol 2, posts there, and archives Club. Returns Vol 2's member link.
fn club_and_vol2(dir: &tempfile::TempDir, private: bool) -> String {
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    run(&alice, &["init"]);
    run(&bob, &["init"]);
    let mut create = vec!["create", "Club"];
    if private {
        create.push("--private");
    }
    run(&alice, &create);
    let posted = run(
        &alice,
        &["Club", "post", "General", "Welcome", "--text", "hello all"],
    );
    let post = posted.split_whitespace().nth(1).unwrap();
    let invite = run(&alice, &["Club", "invite"]);
    let link = invite.lines().last().unwrap().to_string();
    let (server, peer) = serve(&alice);
    run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    // Bob comments, so Vol 2 carries an entry by someone besides Alice.
    let said = run(&bob, &["Club", "comment", post, "--text", "Bob says hello"]);
    let comment = said.split_whitespace().nth(1).unwrap().to_string();
    run(&bob, &["Club", "sync", &peer, "--lan"]);
    stop(server);
    run(&alice, &["Club", "approve", &comment]);

    let started = run(&alice, &["Club", "successor", "Vol 2"]);
    let vol2 = started.lines().next().unwrap().rsplit(' ').next().unwrap();
    run(&alice, &["Club", "archive", "--successor", vol2]);
    let news = &["Vol 2", "post", "General", "New volume", "--text", "hi"];
    run(&alice, news);
    let said = run(&alice, &["Vol 2", "link"]);
    let link = said.lines().last().unwrap().to_string();
    assert!(
        link.contains("&from=") && link.contains("&snapshot="),
        "{link}"
    );
    assert!(!link.contains("invite="), "{link}");
    link
}

fn bob_joins_vol2(private: bool) {
    let dir = tempfile::tempdir().unwrap();
    let link = club_and_vol2(&dir, private);
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");

    let (server, peer) = serve(&alice);
    let joined = run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    assert!(joined.contains("Joined"), "{joined}");
    assert!(!joined.contains("hasn't counted"), "{joined}");
    let list = run(&bob, &["Vol 2", "list"]);
    assert!(list.contains("Welcome"), "carried: {list}");
    assert!(list.contains("New volume"), "{list}");
    run(
        &bob,
        &["Vol 2", "post", "General", "Bob too", "--text", "hi"],
    );
}

#[test]
fn a_member_joins_a_public_successor_with_no_invite() {
    bob_joins_vol2(false);
}

#[test]
fn a_member_joins_a_private_successor_with_no_invite() {
    bob_joins_vol2(true);
}

#[test]
fn a_newcomer_joins_a_successor_by_invite() {
    let dir = tempfile::tempdir().unwrap();
    club_and_vol2(&dir, false);
    let alice = dir.path().join("alice");
    let dave = dir.path().join("dave");
    run(&dave, &["init"]);
    let invite = run(&alice, &["Vol 2", "invite"]);
    let link = invite.lines().last().unwrap().to_string();
    assert!(link.contains("&snapshot="), "{link}");

    let (server, peer) = serve(&alice);
    let joined = run(&dave, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    assert!(joined.contains("Joined"), "{joined}");
    let list = run(&dave, &["Vol 2", "list"]);
    assert!(list.contains("Welcome"), "carried: {list}");
    assert!(list.contains("New volume"), "{list}");
    let post = list
        .lines()
        .find(|l| l.contains("Welcome"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let theirs = run(&alice, &["Vol 2", "show", post]);
    assert!(theirs.contains("Bob says hello"), "alice side: {theirs}");
    let shown = run(&dave, &["Vol 2", "show", post]);
    assert!(
        shown.contains("Bob says hello"),
        "Bob's log came too: {shown}"
    );
    assert!(
        !run(&dave, &["journals"]).contains("  Club  ("),
        "Dave never got Club itself"
    );
}
