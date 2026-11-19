// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Runs the steps in TRY.md with the real `journal` program. If you change
//! one, change the other.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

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

    run(&alice, &["journal", "create", "RC"]);
    assert!(run(&alice, &["topics", "RC"]).contains("General"));
    let post = second_word(&run(
        &alice,
        &[
            "post",
            "RC",
            "General",
            "My quad build",
            "--text",
            "Frame: 5 inch",
        ],
    ));
    assert!(run(&alice, &["list", "RC"]).contains("My quad build"));

    let invite = run(&alice, &["invite", "RC"]);
    let link = invite.lines().last().unwrap();
    run(&alice, &["export", "RC", usb]);

    run(&bob, &["join", link, usb]);
    let comment = second_word(&run(
        &bob,
        &["comment", "RC", &post, "--text", "Nice build!"],
    ));
    run(&bob, &["export", "RC", usb]);

    run(&alice, &["import", usb]);
    assert!(run(&alice, &["show", "RC", &post]).contains("[waiting for a mod to approve]"));
    assert!(run(&alice, &["members", "RC"]).contains("on probation"));
    run(&alice, &["approve", "RC", &comment]);
    assert!(run(&alice, &["show", "RC", &post]).contains("Nice build!"));

    run(&alice, &["hide", "RC", &comment, "--reason", "off_topic"]);
    let hidden = run(&alice, &["show", "RC", &post]);
    assert!(hidden.contains("[hidden by ~") && !hidden.contains("Nice build!"));
    assert!(run(&alice, &["show", "RC", &post, "--reveal"]).contains("Nice build!"));
    run(&alice, &["unhide", "RC", &comment]);
    let log = run(&alice, &["modlog", "RC"]);
    assert!(log.contains("mod.hide") && log.contains("mod.unhide"));

    run(&alice, &["export", "RC", usb]);
    run(&bob, &["import", usb]);
    assert!(run(&bob, &["show", "RC", &post]).contains("Nice build!"));
    assert!(run(&bob, &["search", "RC", "quad build"]).contains(&post));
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
    run(&home, &["journal", "create", "RC"]);
    let mut child = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(&home)
        .args(["post", "RC", "General", "Piped"])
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
    let shown = run(&home, &["show", "RC", &post]);
    assert!(shown.contains("line one\nline two"));
}
