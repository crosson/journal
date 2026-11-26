// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Deleting a journal from this computer (SPEC §12.2).

use journal_core::Seed;
use journal_core::journal::Admission;
use journal_daemon::delete_local::{delete_local, sharing_key};
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::journals::{self, folder_for};
use journal_daemon::sign::now_ms;
use journal_daemon::successor::start_successor;
use journal_daemon::{DaemonError, Home, me, put_away};

fn plan(name: &str) -> Plan {
    Plan {
        name: name.to_string(),
        description: String::new(),
        template: Template::Classic,
        private: false,
        admission: Admission::Invite,
        probation: Probation::Standard,
    }
}

fn new_home(dir: &tempfile::TempDir) -> Home {
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    home
}

#[test]
fn delete_takes_the_folder_and_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let home = new_home(&dir);
    let seed = Seed::from_bytes([7; 32]);
    let first = found(&home, &seed, &plan("Apples")).unwrap();
    let (id, old_me) = (first.store.id(), first.me.id);
    put_away::put_away(&home, &id).unwrap();
    drop(first);

    delete_local(&home, &id).unwrap();
    assert!(!folder_for(&home, &id).exists());
    assert!(journals::list(&home).unwrap().is_empty());
    assert!(
        put_away::ids(&home).unwrap().is_empty(),
        "off the put-away list too"
    );
    assert!(me::list(&home).unwrap().is_empty(), "the key is gone");
    let identities = journal_store::IdentityStore::open(&home.identities_dir()).unwrap();
    assert!(
        identities.load_all().unwrap().contains_key(&old_me),
        "the log stays"
    );

    let again = found(&home, &seed, &plan("Apples")).unwrap();
    assert_ne!(again.me.id, old_me, "coming back is a new identity");
    assert_ne!(again.me.branch, 0, "the branch is never used again");
}

#[test]
fn a_key_another_journal_uses_stays() {
    let dir = tempfile::tempdir().unwrap();
    let home = new_home(&dir);
    let old = found(&home, &Seed::from_bytes([7; 32]), &plan("Club")).unwrap();
    let next = start_successor(
        &home,
        &old.store,
        &old.me,
        &old.identities,
        "Club",
        12,
        now_ms(),
    )
    .unwrap();
    let (old_id, next_id) = (old.store.id(), next.id());
    drop((old, next));

    let sharing = sharing_key(&home, &old_id).unwrap();
    assert_eq!(sharing.len(), 1);
    assert_eq!(sharing[0].id, next_id);

    delete_local(&home, &old_id).unwrap();
    assert_eq!(me::list(&home).unwrap().len(), 1, "the key stays");
    journals::open(&home, &journal_daemon::hex::digest_hex(&next_id)).unwrap();

    assert!(sharing_key(&home, &next_id).unwrap().is_empty());
    delete_local(&home, &next_id).unwrap();
    assert!(me::list(&home).unwrap().is_empty(), "now the key goes");
}

#[test]
fn only_a_journal_here_can_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let home = new_home(&dir);
    let missing = journal_core::Id::hash_of(b"not here");
    assert!(matches!(
        delete_local(&home, &missing),
        Err(DaemonError::NoSuchJournal(_))
    ));
}
