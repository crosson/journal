// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{journal, person};
use journal_cli::CliError;
use journal_cli::topics::list_topics;
use journal_daemon::hex::digest_hex;
use journal_daemon::journals;
use journal_daemon::put_away;
use journal_daemon::{DaemonError, me};

/// Every entry we wrote was accepted, and nothing waits.
fn all_accepted(open: &journals::OpenJournal) {
    let state = open.store.state();
    assert!(state.rejected.is_empty(), "{:?}", state.rejected);
    assert!(state.not_placed.is_empty());
    assert_eq!(state.accepted.len(), open.store.placed().len());
}

#[test]
fn a_classic_journal_has_admin_general_and_pinned_rules() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "RC Forum"]).unwrap();
    let open = journals::open(&home, "RC Forum").unwrap();
    all_accepted(&open);

    let topics = list_topics(&open).unwrap();
    let names: Vec<(&str, &str)> = topics
        .iter()
        .map(|t| (t.title.as_str(), t.post_rights.as_str()))
        .collect();
    assert_eq!(names, vec![("Admin", "mods"), ("General", "members")]);

    let (title, pin, locked): (String, Option<i64>, bool) = open
        .store
        .index()
        .connection()
        .query_row("SELECT title, pin, locked FROM posts", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .unwrap();
    assert_eq!((title.as_str(), pin, locked), ("Rules", Some(1), true));
}

#[test]
fn a_blank_journal_has_no_topics() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Book Club", "--blank"]).unwrap();
    let open = journals::open(&home, "Book Club").unwrap();
    assert!(list_topics(&open).unwrap().is_empty());
    assert_eq!(open.store.placed().len(), 1, "just the genesis");
}

#[test]
fn each_journal_gets_its_own_identity_and_you_are_admin() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "One", "--blank"]).unwrap();
    journal(&path, &["create", "Two", "--blank"]).unwrap();
    let one = journals::open(&home, "One").unwrap();
    let two = journals::open(&home, "Two").unwrap();
    assert_ne!(one.me.id, two.me.id, "not linkable (SPEC §4.9)");
    assert_eq!(me::list(&home).unwrap().len(), 2);
    let role: String = one
        .store
        .index()
        .connection()
        .query_row("SELECT role FROM members", [], |row| row.get(0))
        .unwrap();
    assert_eq!(role, "admin");
}

#[test]
fn topics_can_be_added_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    journal(
        &path,
        &[
            "Club",
            "topic",
            "create",
            "Fiction",
            "--description",
            "Novels",
        ],
    )
    .unwrap();
    journal(&path, &["Club", "topic", "create", "News", "--mods-only"]).unwrap();
    let printed = journal(&path, &["Club", "topics"]).unwrap();
    assert!(printed.contains("Fiction"));
    assert!(printed.contains("News  (mods post)"));
    let open = journals::open(&home, "Club").unwrap();
    all_accepted(&open);
    let description: String = open
        .store
        .index()
        .connection()
        .query_row(
            "SELECT description FROM topics WHERE title = 'Fiction'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(description, "Novels");
}

#[test]
fn many_entries_keep_one_clean_device_chain() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Busy"]).unwrap();
    for n in 0..20 {
        let title = format!("Topic {n}");
        journal(&path, &["Busy", "topic", "create", &title]).unwrap();
    }
    let open = journals::open(&home, "Busy").unwrap();
    all_accepted(&open);
    let device = open.me.device.public_key();
    let mut seqs: Vec<u64> = open
        .store
        .placed()
        .iter()
        .filter(|e| e.envelope.signer == device)
        .map(|e| e.envelope.seq)
        .collect();
    seqs.sort();
    let expected: Vec<u64> = (0..seqs.len() as u64).collect();
    assert_eq!(seqs, expected);
    for entry in open.store.placed() {
        assert!(entry.envelope.parents.len() <= 16);
    }
}

#[test]
fn journals_are_found_by_name_or_id_start() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    let id = journals::open(&home, "Club").unwrap().store.id();
    let start: String = digest_hex(&id).chars().take(6).collect();
    assert_eq!(journals::open(&home, &start).unwrap().store.id(), id);
    let listed = journal(&path, &["journals"]).unwrap();
    assert!(listed.contains("Club") && listed.contains(&start));
    assert!(
        listed.contains("Club  (admin)"),
        "your role shows: {listed}"
    );
    put_away::put_away(&home, &id).unwrap();
    let listed = journal(&path, &["journals"]).unwrap();
    assert!(listed.contains("Club  (admin, put away)"), "{listed}");

    assert!(matches!(
        journals::open(&home, "Nope"),
        Err(DaemonError::NoSuchJournal(_))
    ));
    let too_short: String = start.chars().take(3).collect();
    assert!(matches!(
        journals::open(&home, &too_short),
        Err(DaemonError::NoSuchJournal(_))
    ));
}

#[test]
fn two_journals_with_one_name_need_an_id() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    assert!(matches!(
        journals::open(&home, "Club"),
        Err(DaemonError::TooManyMatches(_))
    ));
}

#[test]
fn bad_words_get_a_clear_message() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = person(&dir, "alice");
    let error = journal(&path, &["Club", "topic", "create"]).unwrap_err();
    assert!(error.to_string().contains("Club topic create"));
    assert!(matches!(
        journal(&path, &["Club", "topic", "create", "X", "--description"]),
        Err(CliError::Usage(_))
    ));
}

#[test]
fn put_away_bring_back_and_delete_from_this_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    let id = journals::open(&home, "Club").unwrap().store.id();

    journal(&path, &["Club", "put-away"]).unwrap();
    assert!(put_away::ids(&home).unwrap().contains(&id));
    journal(&path, &["Club", "bring-back"]).unwrap();
    assert!(put_away::ids(&home).unwrap().is_empty());

    let asked = journal(&path, &["Club", "delete-local"]).unwrap();
    assert!(
        asked.contains("--sure") && asked.contains("goes too"),
        "{asked}"
    );
    assert!(journals::open(&home, "Club").is_ok(), "nothing gone yet");

    let done = journal(&path, &["Club", "delete-local", "--sure"]).unwrap();
    assert!(done.contains("Deleted Club"), "{done}");
    assert!(journals::list(&home).unwrap().is_empty());
    assert!(
        journal_daemon::me::list(&home).unwrap().is_empty(),
        "key gone"
    );
}

#[test]
fn renew_adds_a_fresh_cert_and_other_commands_renew_only_when_due() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = person(&dir, "alice");
    journal(&path, &["create", "Club", "--blank"]).unwrap();
    let mine = &me::list(&home).unwrap()[0];
    let log_len = || {
        journal_store::IdentityStore::open(&home.identities_dir())
            .unwrap()
            .entries(&mine.id)
            .unwrap()
            .len()
    };
    let before = log_len();
    journal(&path, &["journals"]).unwrap();
    assert_eq!(log_len(), before, "a year left: nothing to renew");

    let said = journal(&path, &["renew"]).unwrap();
    assert!(said.contains("Renewed 1"), "{said}");
    assert_eq!(log_len(), before + 1, "one new cert");
    let expires = journal_daemon::devices::expires(&home, mine)
        .unwrap()
        .unwrap();
    let year = 365 * 24 * 60 * 60 * 1000;
    assert!(expires > journal_daemon::sign::now_ms() + year - 60_000);
}
