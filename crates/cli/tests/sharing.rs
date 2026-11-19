// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use common::{journal, person};
use journal_cli::CliError;
use journal_cli::home::Home;
use journal_cli::journals;
use journal_core::Id;
use journal_store::{BodyStore, IdentityStore};

/// The ID a command printed, like "Posted 09355dccb73d".
fn id_in(printed: &str) -> String {
    printed.split_whitespace().nth(1).unwrap().to_string()
}

/// The link `invite` printed: its last line.
fn link_in(printed: &str) -> String {
    printed.lines().last().unwrap().to_string()
}

struct Two {
    alice: PathBuf,
    alice_home: Home,
    bob: PathBuf,
    bob_home: Home,
    usb: PathBuf,
    post: String,
}

/// Alice founds RC and posts; Bob joins from her export. Bob has not
/// exported back yet.
fn alice_and_bob(dir: &tempfile::TempDir) -> Two {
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

fn accepted(home: &Home) -> BTreeSet<Id> {
    let open = journals::open(home, "RC").unwrap();
    open.store.state().accepted.keys().copied().collect()
}

fn usb(two: &Two) -> &str {
    two.usb.to_str().unwrap()
}

#[test]
fn two_people_share_a_journal_by_copying_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(
        &two.bob,
        &["comment", "RC", &two.post, "--text", "Hi from Bob"],
    )
    .unwrap();
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    let printed = journal(&two.alice, &["import", usb(&two)]).unwrap();
    assert!(printed.contains("Took in 2 new entries"), "{printed}");

    assert_eq!(accepted(&two.alice_home), accepted(&two.bob_home));
    let shown = journal(&two.alice, &["show", "RC", &two.post, "--reveal"]).unwrap();
    assert!(shown.contains("Hi from Bob"));
    assert!(
        shown.contains("[waiting for a mod to approve]"),
        "Bob is on probation"
    );
}

#[test]
fn bob_gets_his_own_unlinkable_identity() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let alice = journals::open(&two.alice_home, "RC").unwrap();
    let bob = journals::open(&two.bob_home, "RC").unwrap();
    assert_ne!(alice.me.id, bob.me.id);
    let members: i64 = bob
        .store
        .index()
        .connection()
        .query_row("SELECT count(*) FROM members", [], |row| row.get(0))
        .unwrap();
    assert_eq!(members, 2);
}

#[test]
fn a_used_up_invite_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let link = link_in(&journal(&two.alice, &["invite", "RC"]).unwrap());
    journal(&two.alice, &["export", "RC", usb(&two)]).unwrap();
    let (carol, carol_home) = person(&dir, "carol");
    journal(&carol, &["join", &link, usb(&two)]).unwrap();
    // Carol's admit must be on the stick for Dave to see the invite is used.
    // (Two people joining without seeing each other may both get in, SPEC §6.6.)
    journal(&carol, &["export", "RC", usb(&two)]).unwrap();

    let (dave, dave_home) = person(&dir, "dave");
    let error = journal(&dave, &["join", &link, usb(&two)]).unwrap_err();
    assert!(error.to_string().contains("no uses left"), "{error}");
    assert!(journals::list(&dave_home).unwrap().is_empty());
    assert_eq!(journals::list(&carol_home).unwrap().len(), 1);
}

#[test]
fn links_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let (carol, _) = person(&dir, "carol");
    for bad in [
        "http://example.com",
        "jrnl:zz?invite=00",
        "jrnl:01?invite=00",
    ] {
        assert!(matches!(
            journal(&carol, &["join", bad, usb(&two)]),
            Err(CliError::BadLink(_))
        ));
    }
    let journal_only = format!(
        "jrnl:{}",
        journal_cli::hex::id_to_hex(&journals::open(&two.alice_home, "RC").unwrap().store.id())
    );
    assert!(matches!(
        journal(&carol, &["join", &journal_only, usb(&two)]),
        Err(CliError::NoInviteInLink)
    ));
    let wrong_secret = format!("{journal_only}?invite={}", "ab".repeat(32));
    assert!(matches!(
        journal(&carol, &["join", &wrong_secret, usb(&two)]),
        Err(CliError::NoSuchInvite)
    ));
}

#[test]
fn join_and_import_say_when_they_do_not_fit() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let link = link_in(&journal(&two.alice, &["invite", "RC"]).unwrap());
    assert!(matches!(
        journal(&two.bob, &["join", &link, usb(&two)]),
        Err(CliError::AlreadyHere)
    ));
    let (carol, _) = person(&dir, "carol");
    assert!(matches!(
        journal(&carol, &["import", usb(&two)]),
        Err(CliError::JoinFirst)
    ));
}

#[test]
fn importing_twice_takes_nothing_new() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    journal(&two.alice, &["import", usb(&two)]).unwrap();
    let again = journal(&two.alice, &["import", usb(&two)]).unwrap();
    assert!(again.contains("Took in 0 new entries"), "{again}");
}

#[test]
fn exports_never_carry_removed_or_kept_words() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let printed = journal(
        &two.alice,
        &["post", "RC", "General", "Oops", "--text", "secret plans"],
    )
    .unwrap();
    let oops = id_in(&printed);
    journal(&two.alice, &["delete", "RC", &oops]).unwrap();
    journal(&two.alice, &["export", "RC", usb(&two)]).unwrap();

    let open = journals::open(&two.alice_home, "RC").unwrap();
    let id = journal_cli::content::find_entry(&open, &oops).unwrap();
    let hash = open
        .store
        .placed()
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.envelope.body_hash)
        .unwrap();
    let bodies = BodyStore::open(&two.usb.join("bodies")).unwrap();
    assert_eq!(bodies.get(&hash).unwrap(), None);
}

#[test]
fn an_export_goes_only_into_an_empty_folder_or_an_old_export() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let busy = dir.path().join("busy");
    fs::create_dir(&busy).unwrap();
    fs::write(busy.join("notes.txt"), "mine").unwrap();
    assert!(matches!(
        journal(&two.alice, &["export", "RC", busy.to_str().unwrap()]),
        Err(CliError::NotAnExport(_))
    ));
    assert_eq!(fs::read_to_string(busy.join("notes.txt")).unwrap(), "mine");
    journal(&two.alice, &["export", "RC", usb(&two)]).unwrap();
    journal(&two.alice, &["export", "RC", usb(&two)]).unwrap();
}

#[test]
fn reading_an_export_never_changes_it() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    let file = two.usb.join("journal.jrnl");
    let len = fs::metadata(&file).unwrap().len();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(len - 3)
        .unwrap();
    journal(&two.alice, &["import", usb(&two)]).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().len(), len - 3);
}

#[test]
fn a_damaged_body_in_an_export_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(
        &two.bob,
        &["comment", "RC", &two.post, "--text", "Hi from Bob"],
    )
    .unwrap();
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    for sub in fs::read_dir(two.usb.join("bodies")).unwrap() {
        for body in fs::read_dir(sub.unwrap().path()).unwrap() {
            fs::write(body.unwrap().path(), b"junk").unwrap();
        }
    }
    let printed = journal(&two.alice, &["import", usb(&two)]).unwrap();
    assert!(
        printed.contains("1 waiting"),
        "the comment waits for its body: {printed}"
    );
}

#[test]
fn only_the_identity_logs_the_journal_needs_are_taken() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    // Plant a stranger's identity log in the export.
    let (eve, eve_home) = person(&dir, "eve");
    journal(&eve, &["identity", "new"]).unwrap();
    let eve_id = journal_cli::me::list(&eve_home).unwrap()[0].id;
    let planted = IdentityStore::open(&two.usb.join("identities")).unwrap();
    let eve_store = IdentityStore::open(&eve_home.identities_dir()).unwrap();
    for entry in eve_store.entries(&eve_id).unwrap() {
        planted.add(&entry).unwrap();
    }

    journal(&two.alice, &["import", usb(&two)]).unwrap();
    let alice_ids = IdentityStore::open(&two.alice_home.identities_dir()).unwrap();
    assert!(!alice_ids.identities().unwrap().contains(&eve_id));
}

#[test]
fn an_export_with_a_bad_record_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.bob, &["comment", "RC", &two.post, "--text", "Hi"]).unwrap();
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    let before = accepted(&two.alice_home);
    damage_middle(&two.usb.join("journal.jrnl"));
    assert!(journal(&two.alice, &["import", usb(&two)]).is_err());
    assert_eq!(accepted(&two.alice_home), before);
}

/// Flip a byte in the middle of the file, inside some record.
fn damage_middle(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    fs::write(path, bytes).unwrap();
}

#[test]
fn entries_hidden_in_someone_elses_identity_file_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    let (eve, eve_home) = person(&dir, "eve");
    journal(&eve, &["identity", "new"]).unwrap();
    let eve_id = journal_cli::me::list(&eve_home).unwrap()[0].id;
    let eve_log = IdentityStore::open(&eve_home.identities_dir())
        .unwrap()
        .entries(&eve_id)
        .unwrap();
    // Tuck Eve's entries inside Bob's identity file on the stick.
    let bob_id = journals::open(&two.bob_home, "RC").unwrap().me.id;
    let bob_file = two
        .usb
        .join("identities")
        .join(format!("{}.jrnl", journal_cli::hex::id_to_hex(&bob_id)));
    let mut file = journal_store::JournalFile::open(&bob_file).unwrap().file;
    for entry in &eve_log {
        file.append(entry).unwrap();
    }
    drop(file);

    journal(&two.alice, &["import", usb(&two)]).unwrap();
    let alice_ids = IdentityStore::open(&two.alice_home.identities_dir()).unwrap();
    assert!(!alice_ids.identities().unwrap().contains(&eve_id));
}

#[test]
fn bad_body_proofs_are_not_passed_on_in_exports() {
    use journal_cli::sign::{Draft, sign_draft};
    use journal_core::cbor::Value;
    use journal_core::journal::JournalFacts;

    let dir = tempfile::tempdir().unwrap();
    let two = alice_and_bob(&dir);
    let bob = journals::open(&two.bob_home, "RC").unwrap();
    let topic = journal_cli::content::find_topic(&bob, "General").unwrap();
    let last = bob
        .store
        .placed()
        .iter()
        .filter(|e| e.envelope.signer == bob.me.device.public_key())
        .max_by_key(|e| e.envelope.seq)
        .unwrap()
        .clone();
    // A post whose title breaks the one-line rule, signed by Bob's device.
    let facts = JournalFacts::PostCreate { topic };
    let words = Value::Map(vec![
        (Value::Uint(0), Value::Text("two\nlines".to_string())),
        (Value::Uint(1), Value::Text("body".to_string())),
    ]);
    let draft = Draft {
        log: Some(bob.store.id()),
        author: Some(bob.me.id),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: last.envelope.seq + 1,
        prev: Some(last.id),
        parents: vec![last.id],
        words: Some(words),
        not_before: last.envelope.ts,
    };
    let bad = sign_draft(draft, &bob.me.device).unwrap();
    drop(bob);
    journal(&two.bob, &["export", "RC", usb(&two)]).unwrap();
    let mut file = journal_store::JournalFile::open(&two.usb.join("journal.jrnl"))
        .unwrap()
        .file;
    file.append(&bad.entry).unwrap();
    drop(file);
    BodyStore::open(&two.usb.join("bodies"))
        .unwrap()
        .put(&bad.body.unwrap())
        .unwrap();

    journal(&two.alice, &["import", usb(&two)]).unwrap();
    let alice = journals::open(&two.alice_home, "RC").unwrap();
    assert_eq!(
        alice.store.state().bad_bodies.len(),
        1,
        "Alice keeps the proof"
    );
    drop(alice);
    let out = dir.path().join("out");
    journal(&two.alice, &["export", "RC", out.to_str().unwrap()]).unwrap();
    let exported = journal_store::JournalFile::read(&out.join("journal.jrnl")).unwrap();
    assert!(!exported.iter().any(|e| e.id == bad.entry.id));
}
