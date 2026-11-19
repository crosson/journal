#![allow(dead_code)]

use std::path::{Path, PathBuf};

use journal_cli::home::Home;
use journal_cli::{CliError, run};

/// Run a command with this home; return what it printed.
pub fn journal(home: &Path, words: &[&str]) -> Result<String, CliError> {
    let mut typed = vec!["--home".to_string(), home.display().to_string()];
    typed.extend(words.iter().map(|w| w.to_string()));
    let mut out = Vec::new();
    run(&typed, &mut std::io::empty(), &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

/// A set-up home called `name` inside `dir`.
pub fn person(dir: &tempfile::TempDir, name: &str) -> (PathBuf, Home) {
    let path = dir.path().join(name);
    journal(&path, &["init"]).unwrap();
    let home = Home::find(Some(path.clone())).unwrap();
    (path, home)
}

/// The ID a command printed, like "Posted 09355dccb73d".
pub fn id_in(printed: &str) -> String {
    printed.split_whitespace().nth(1).unwrap().to_string()
}

/// The link `invite` printed: its last line.
pub fn link_in(printed: &str) -> String {
    printed.lines().last().unwrap().to_string()
}

pub struct Two {
    pub alice: PathBuf,
    pub alice_home: Home,
    pub bob: PathBuf,
    pub bob_home: Home,
    pub usb: PathBuf,
    pub post: String,
}

/// Alice founds RC and posts; Bob joins from her export. Bob has not
/// exported back yet.
pub fn alice_and_bob(dir: &tempfile::TempDir) -> Two {
    let (alice, alice_home) = person(dir, "alice");
    let (bob, bob_home) = person(dir, "bob");
    let usb = dir.path().join("usb");
    journal(&alice, &["journal", "create", "RC"]).unwrap();
    let printed = journal(
        &alice,
        &[
            "post",
            "RC",
            "General",
            "Quad build",
            "--text",
            "Motors: 2207",
        ],
    )
    .unwrap();
    let post = id_in(&printed);
    let link = link_in(&journal(&alice, &["invite", "RC"]).unwrap());
    journal(&alice, &["export", "RC", usb.to_str().unwrap()]).unwrap();
    journal(&bob, &["join", &link, usb.to_str().unwrap()]).unwrap();
    Two {
        alice,
        alice_home,
        bob,
        bob_home,
        usb,
        post,
    }
}

pub fn usb(two: &Two) -> &str {
    two.usb.to_str().unwrap()
}
