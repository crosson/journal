// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Runs the steps in TRY.md with the real `journal` program. If you change
//! one, change the other.

mod server;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use server::{serve, stop};

/// Run `journal --home HOME words...`. Returns what it printed; panics if
/// it failed, showing what it said.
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

/// The ID a command printed, like "Posted 09355dccb73d" (what `awk '{print $2}'` takes).
fn second_word(printed: &str) -> String {
    printed.split_whitespace().nth(1).unwrap().to_string()
}

#[test]
fn the_try_md_walkthrough_works() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    let usb = dir.path().join("usb");
    let usb = usb.to_str().unwrap();

    // 2. One machine, two people.
    assert!(run(&alice, &["init"]).contains("24 words"));
    run(&bob, &["init"]);

    run(&alice, &["create", "RC"]);
    assert!(run(&alice, &["RC", "topics"]).contains("General"));
    let post = second_word(&run(
        &alice,
        &[
            "RC",
            "post",
            "General",
            "My quad build",
            "--text",
            "Frame: 5 inch",
        ],
    ));
    assert!(run(&alice, &["RC", "list"]).contains("My quad build"));

    let invite = run(&alice, &["RC", "invite"]);
    let link = invite.lines().last().unwrap();
    run(&alice, &["RC", "export", usb]);

    run(&bob, &["join", link, usb]);
    let comment = second_word(&run(
        &bob,
        &["RC", "comment", &post, "--text", "Nice build!"],
    ));
    run(&bob, &["RC", "export", usb]);

    run(&alice, &["import", usb]);
    assert!(run(&alice, &["RC", "show", &post]).contains("[waiting for a mod to approve]"));
    assert!(run(&alice, &["RC", "members"]).contains("on probation"));
    run(&alice, &["RC", "approve", &comment]);
    assert!(run(&alice, &["RC", "show", &post]).contains("Nice build!"));

    run(&alice, &["RC", "hide", &comment, "--reason", "off_topic"]);
    let hidden = run(&alice, &["RC", "show", &post]);
    assert!(hidden.contains("[hidden by ~") && !hidden.contains("Nice build!"));
    assert!(run(&alice, &["RC", "show", &post, "--reveal"]).contains("Nice build!"));
    run(&alice, &["RC", "unhide", &comment]);
    let log = run(&alice, &["RC", "modlog"]);
    assert!(log.contains("mod.hide") && log.contains("mod.unhide"));

    run(&alice, &["RC", "export", usb]);
    run(&bob, &["import", usb]);
    assert!(run(&bob, &["RC", "show", &post]).contains("Nice build!"));
    assert!(run(&bob, &["RC", "search", "quad build"]).contains(&post));
}

#[test]
fn the_try_md_network_walkthrough_works() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");

    // 4. Over the network, on one machine.
    run(&alice, &["init"]);
    run(&bob, &["init"]);
    run(&alice, &["create", "Club", "--private"]);
    let post = second_word(&run(
        &alice,
        &["Club", "post", "General", "Welcome", "--text", "Hello all"],
    ));
    let invite = run(&alice, &["Club", "invite"]);
    let link = invite.lines().last().unwrap();

    let (server, peer) = serve(&alice);
    let address = peer.split('@').nth(1).unwrap();
    assert!(run(&bob, &["join", link, "--via", address, "--lan"]).contains("Joined"));
    assert!(run(&bob, &["Club", "list"]).contains("Welcome"));
    let comment = second_word(&run(
        &bob,
        &["Club", "comment", &post, "--text", "Hi Alice"],
    ));
    assert!(run(&bob, &["Club", "sync", "--lan"]).contains(": done"));
    stop(server);

    assert!(run(&alice, &["Club", "show", &post]).contains("[waiting for a mod to approve]"));
    run(&alice, &["Club", "approve", &comment]);
    assert!(run(&alice, &["Club", "show", &post]).contains("Hi Alice"));
}

#[test]
fn mistakes_exit_with_an_error_and_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(dir.path().join("nobody"))
        .arg("fly")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.starts_with("journal: I don't understand 'fly'"),
        "{error}"
    );
}

#[test]
fn words_can_be_piped_into_the_real_program() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    run(&home, &["init"]);
    run(&home, &["create", "RC"]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(&home)
        .args(["RC", "post", "General", "Piped"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"line one\nline two\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let post = second_word(&String::from_utf8(output.stdout).unwrap());
    let shown = run(&home, &["RC", "show", &post]);
    assert!(shown.contains("line one\nline two"));
}
