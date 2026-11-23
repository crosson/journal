// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use journal_cli::{CliError, run};
use journal_core::identity::{Action, build_identity, check_device};
use journal_core::{Id, root_key};
use journal_daemon::Home;
use journal_daemon::me;
use journal_daemon::sign::now_ms;
use journal_store::IdentityStore;

fn journal(home: &Path, words: &[&str]) -> Result<String, CliError> {
    let mut typed = vec!["--home".to_string(), home.display().to_string()];
    typed.extend(words.iter().map(|w| w.to_string()));
    let mut out = Vec::new();
    run(&typed, &mut std::io::empty(), &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

fn set_up(dir: &tempfile::TempDir) -> (std::path::PathBuf, Home) {
    let path = dir.path().join("alice");
    journal(&path, &["init"]).unwrap();
    let home = Home::at(path.clone());
    (path, home)
}

#[test]
fn a_new_identity_shows_in_whoami() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    assert!(
        journal(&path, &["whoami"])
            .unwrap()
            .contains("No identities yet")
    );
    journal(&path, &["identity", "new"]).unwrap();
    let mine = me::list(&home).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].branch, 0);
    let hex = journal_daemon::hex::digest_hex(&mine[0].id);
    assert!(journal(&path, &["whoami"]).unwrap().contains(&hex));
}

#[test]
fn the_log_checks_out_and_the_device_may_post_anywhere() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    journal(&path, &["identity", "new"]).unwrap();
    let mine = &me::list(&home).unwrap()[0];

    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let log = store.entries(&mine.id).unwrap();
    assert_eq!(log.len(), 2, "inception and one device cert");
    let state = build_identity(&mine.id, &log).unwrap();
    assert!(state.rejected.is_empty());

    let seed = journal_cli::seed_file::read_seed(&home).unwrap();
    assert_eq!(
        state.root,
        root_key(&seed, 0, 0).public_key(),
        "root from branch 0"
    );
    let any_journal = Id::hash_of(b"some journal");
    let device = mine.device.public_key();
    for action in [Action::Post, Action::Moderate, Action::Invite] {
        assert!(check_device(&state, &device, &any_journal, action, now_ms()).is_ok());
    }
    assert!(
        check_device(&state, &device, &any_journal, Action::Sync, now_ms()).is_err(),
        "an app key doesn't need sync"
    );
}

#[test]
fn each_identity_uses_its_own_branch_and_keys() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    journal(&path, &["identity", "new"]).unwrap();
    journal(&path, &["identity", "new"]).unwrap();
    let mine = me::list(&home).unwrap();
    assert_eq!(
        mine.iter().map(|m| m.branch).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_ne!(mine[0].id, mine[1].id);
    assert_ne!(mine[0].device.public_key(), mine[1].device.public_key());

    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let seed = journal_cli::seed_file::read_seed(&home).unwrap();
    let second = build_identity(&mine[1].id, &store.entries(&mine[1].id).unwrap()).unwrap();
    assert_eq!(second.root, root_key(&seed, 1, 0).public_key());
}

#[test]
fn the_device_key_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    journal(&path, &["identity", "new"]).unwrap();
    let mine = &me::list(&home).unwrap()[0];
    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let state = build_identity(&mine.id, &store.entries(&mine.id).unwrap()).unwrap();
    let certified: Vec<_> = state.certs.iter().map(|c| c.cert.device_pub).collect();
    assert_eq!(certified, vec![mine.device.public_key()]);
}

#[cfg(unix)]
#[test]
fn only_you_can_read_the_device_key() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    journal(&path, &["identity", "new"]).unwrap();
    let key = home.me_dir().join("0").join("device");
    assert_eq!(
        fs::metadata(key).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn a_half_made_branch_is_skipped_and_never_reused() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    fs::create_dir(home.me_dir().join("0")).unwrap();
    journal(&path, &["identity", "new"]).unwrap();
    let mine = me::list(&home).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].branch, 1);
}

#[test]
fn identities_need_init_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nobody");
    assert!(matches!(
        journal(&path, &["identity", "new"]),
        Err(CliError::NotSetUp)
    ));
}

#[test]
fn the_seed_can_rotate_each_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    journal(&path, &["identity", "new"]).unwrap();
    journal(&path, &["identity", "new"]).unwrap();
    let store = IdentityStore::open(&home.identities_dir()).unwrap();
    let seed = journal_cli::seed_file::read_seed(&home).unwrap();
    for mine in me::list(&home).unwrap() {
        let state = build_identity(&mine.id, &store.entries(&mine.id).unwrap()).unwrap();
        let next = root_key(&seed, mine.branch, 1).public_key();
        assert!(state.is_next_root(&next), "branch {}", mine.branch);
    }
}

#[test]
fn a_gap_in_branches_is_never_filled() {
    let dir = tempfile::tempdir().unwrap();
    let (path, home) = set_up(&dir);
    // Branch 1 exists (say, made on this seed elsewhere and copied); 0 does not.
    fs::create_dir(home.me_dir().join("1")).unwrap();
    journal(&path, &["identity", "new"]).unwrap();
    assert_eq!(me::list(&home).unwrap()[0].branch, 2);
}
