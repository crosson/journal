// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Leaving a journal over the network (SPEC §6), with real `journal`
//! programs: the leave reaches a peer before the journal is deleted here.

mod server;

use std::path::Path;
use std::process::Command;

use server::{serve, serve_on, stop};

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

fn member_count(home: &Path) -> usize {
    run(home, &["Club", "members"])
        .lines()
        .filter(|l| l.contains('~'))
        .count()
}

#[test]
fn bob_leaves_and_alice_hears_it() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    run(&alice, &["init"]);
    run(&bob, &["init"]);
    run(&alice, &["create", "Club"]);
    let invite = run(&alice, &["Club", "invite"]);
    let link = invite.lines().last().unwrap().to_string();
    let (server, peer) = serve(&alice);
    run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    let line = server.wait_for("synced Club with", 10);
    assert!(line.is_some(), "serve says when it synced");
    stop(server);
    assert_eq!(member_count(&alice), 2);

    let asked = run(&bob, &["Club", "leave"]);
    assert!(asked.contains("--sure"), "{asked}");
    assert!(
        run(&bob, &["journals"]).contains("Club"),
        "nothing done yet"
    );

    // LAN mode has no lookup: serve where Bob last saw Alice.
    let port = peer.rsplit(':').next().unwrap();
    let (server, _) = serve_on(&alice, port);
    let left = run(&bob, &["Club", "leave", "--sure", "--lan"]);
    stop(server);
    assert!(left.contains("1 peer(s) got it"), "{left}");
    assert!(run(&bob, &["journals"]).contains("No journals"));
    assert_eq!(member_count(&alice), 1, "Alice heard Bob leave");
}

#[test]
fn with_no_peer_to_tell_the_journal_stays() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    run(&alice, &["init"]);
    run(&alice, &["create", "Club"]);
    let asked = run(&alice, &["Club", "leave"]);
    assert!(asked.contains("last admin"), "{asked}");
    let left = run(&alice, &["Club", "leave", "--sure", "--lan"]);
    assert!(left.contains("stays here"), "{left}");
    assert!(run(&alice, &["journals"]).contains("Club"));
}
