// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Two real `journal` programs syncing over the network, on this machine.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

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

fn second_word(printed: &str) -> String {
    printed.split_whitespace().nth(1).unwrap().to_string()
}

/// Start `journal serve --lan` and read its node ID and an IPv4 address.
fn serve(home: &Path) -> (Server, String) {
    serve_on(home, "0")
}

fn serve_on(home: &Path, port: &str) -> (Server, String) {
    let child = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(home)
        .args(["serve", "--lan", "--port", port])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut server = Server(child);
    let mut lines = BufReader::new(server.0.stdout.take().unwrap()).lines();
    let mut node = String::new();
    let mut address = String::new();
    for line in lines.by_ref() {
        let line = line.unwrap();
        if let Some(id) = line.strip_prefix("node ") {
            node = id.to_string();
        }
        if let Some(addr) = line.strip_prefix("address ")
            && address.is_empty()
            && !addr.starts_with('[')
        {
            address = addr.to_string();
        }
        if line.starts_with("press Ctrl-C") {
            break;
        }
    }
    assert!(
        !node.is_empty() && !address.is_empty(),
        "serve printed no address"
    );
    (server, format!("{node}@{address}"))
}

/// A running `journal serve`, stopped even when a test fails partway.
struct Server(Child);

impl Drop for Server {
    /// Stop it the way a person would: Ctrl-C.
    fn drop(&mut self) {
        let pid = self.0.id().to_string();
        let _ = Command::new("kill").args(["-INT", &pid]).status();
        let _ = self.0.wait();
    }
}

fn stop(server: Server) {
    drop(server);
}

#[test]
fn two_programs_sync_over_the_network() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    let usb = dir.path().join("usb");
    let usb = usb.to_str().unwrap();

    run(&alice, &["init"]);
    run(&bob, &["init"]);
    run(&alice, &["create", "RC"]);
    let invite = run(&alice, &["RC", "invite"]);
    let link = invite.lines().last().unwrap();
    run(&alice, &["RC", "export", usb]);
    run(&bob, &["join", link, usb]);

    // Each side now has something the other lacks.
    let post = second_word(&run(
        &alice,
        &[
            "RC",
            "post",
            "General",
            "Fresh news",
            "--text",
            "hot off the press",
        ],
    ));
    run(
        &bob,
        &["RC", "post", "General", "Bob says hi", "--text", "hello"],
    );
    assert!(!run(&alice, &["RC", "members"]).contains("probation"));

    let (server, peer) = serve(&alice);
    let synced = run(&bob, &["RC", "sync", &peer, "--lan"]);
    stop(server);

    assert!(synced.contains(": done"), "{synced}");
    assert!(run(&bob, &["RC", "list"]).contains("Fresh news"));
    assert!(
        run(&alice, &["RC", "members"]).contains("probation"),
        "Bob reached Alice"
    );
    assert!(run(&alice, &["RC", "show", &post]).contains("hot off the press"));

    // The invite link named Alice's node, and Bob remembers where she was.
    let alice_node = peer.split('@').next().unwrap();
    assert!(link.contains(&format!("peer={alice_node}")), "{link}");
    let remembered = std::fs::read_to_string(peers_file(&bob)).unwrap();
    assert!(remembered.contains(&peer), "{remembered}");

    // So a plain sync finds her again, on the same port.
    let port = peer.rsplit(':').next().unwrap();
    run(&alice, &["RC", "post", "General", "Second news"]);
    let (server, _) = serve_on(&alice, port);
    let again = run(&bob, &["RC", "sync", "--lan"]);
    stop(server);
    assert!(again.contains(": done"), "{again}");
    assert!(run(&bob, &["RC", "list"]).contains("Second news"));
}

#[test]
fn the_node_key_is_private_and_stays_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    run(&home, &["init"]);
    let (first, peer) = serve(&home);
    stop(first);
    let (second, again) = serve(&home);
    stop(second);
    let id = |p: &str| p.split('@').next().unwrap().to_string();
    assert_eq!(id(&peer), id(&again));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(home.join("node"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

/// The one journal folder's peers file in a home.
fn peers_file(home: &Path) -> std::path::PathBuf {
    let journals = home.join("journals");
    let folder = std::fs::read_dir(journals)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    folder.join("peers")
}

/// Run `journal`, expecting it to fail; returns what it said on stderr.
fn run_failing(home: &Path, words: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_journal"))
        .arg("--home")
        .arg(home)
        .args(words)
        .output()
        .unwrap();
    assert!(!output.status.success(), "journal {words:?} should fail");
    String::from_utf8(output.stderr).unwrap()
}

/// Alice founds a journal and posts; Bob joins it over the network alone.
fn join_over_the_network(private: bool) {
    let dir = tempfile::tempdir().unwrap();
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
    assert!(link.contains("&entry="), "{link}");

    let (server, peer) = serve(&alice);
    let joined = run(&bob, &["join", &link, "--via", &peer, "--lan"]);
    stop(server);

    assert!(joined.contains("Joined"), "{joined}");
    assert!(
        !joined.contains("hasn't counted"),
        "Bob is a member: {joined}"
    );
    assert!(run(&bob, &["Club", "list"]).contains("Welcome"));
    assert!(
        run(&alice, &["Club", "members"]).contains("probation"),
        "Alice has Bob"
    );
}

#[test]
fn joining_a_public_journal_over_the_network() {
    join_over_the_network(false);
}

#[test]
fn joining_a_private_journal_over_the_network() {
    join_over_the_network(true);
}

#[test]
fn a_wrong_invite_secret_joins_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let alice = dir.path().join("alice");
    let bob = dir.path().join("bob");
    run(&alice, &["init"]);
    run(&bob, &["init"]);
    run(&alice, &["create", "Club", "--private"]);
    let invite = run(&alice, &["Club", "invite"]);
    let link = invite.lines().last().unwrap();
    // Change one hex digit of the secret.
    let at = link.find("invite=").unwrap() + "invite=".len();
    let digit = if &link[at..=at] == "0" { "1" } else { "0" };
    let bad = format!("{}{digit}{}", &link[..at], &link[at + 1..]);

    let (server, peer) = serve(&alice);
    let said = run_failing(&bob, &["join", &bad, "--via", &peer, "--lan"]);
    stop(server);
    assert!(!said.is_empty());
    assert!(
        !run(&bob, &["journals"]).contains("Club"),
        "nothing half joined"
    );
}
