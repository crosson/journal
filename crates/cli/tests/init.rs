// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use journal_cli::{CliError, run};

/// Run a command with this home; return what it printed.
fn journal(home: &Path, words: &[&str]) -> Result<String, CliError> {
    let mut typed = vec!["--home".to_string(), home.display().to_string()];
    typed.extend(words.iter().map(|w| w.to_string()));
    let mut out = Vec::new();
    run(&typed, &mut std::io::empty(), &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

#[test]
fn init_makes_the_folders_and_a_seed() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    let printed = journal(&home, &["init"]).unwrap();
    for sub in ["me", "identities", "journals"] {
        assert!(home.join(sub).is_dir(), "{sub}");
    }
    let saved = fs::read_to_string(home.join("seed")).unwrap();
    assert_eq!(saved.split_whitespace().count(), 24);
    assert!(
        printed.contains(saved.trim()),
        "the printed words are the saved ones"
    );
}

#[cfg(unix)]
#[test]
fn only_you_can_read_the_seed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    journal(&home, &["init"]).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home.join("seed")), 0o600);
    assert_eq!(mode(&home), 0o700);
    assert_eq!(mode(&home.join("me")), 0o700);
}

#[test]
fn init_twice_keeps_the_first_seed() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    journal(&home, &["init"]).unwrap();
    let first = fs::read_to_string(home.join("seed")).unwrap();
    assert!(matches!(
        journal(&home, &["init"]),
        Err(CliError::AlreadySetUp)
    ));
    assert_eq!(fs::read_to_string(home.join("seed")).unwrap(), first);
}

#[test]
fn every_seed_is_new() {
    let dir = tempfile::tempdir().unwrap();
    journal(&dir.path().join("a"), &["init"]).unwrap();
    journal(&dir.path().join("b"), &["init"]).unwrap();
    let a = fs::read_to_string(dir.path().join("a/seed")).unwrap();
    let b = fs::read_to_string(dir.path().join("b/seed")).unwrap();
    assert_ne!(a, b);
}

#[test]
fn whoami_needs_init_first() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    assert!(matches!(
        journal(&home, &["whoami"]),
        Err(CliError::NotSetUp)
    ));
    journal(&home, &["init"]).unwrap();
    let printed = journal(&home, &["whoami"]).unwrap();
    assert!(printed.contains(&home.display().to_string()));
}

#[test]
fn a_damaged_seed_file_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    journal(&home, &["init"]).unwrap();
    fs::write(home.join("seed"), "only three words").unwrap();
    assert!(matches!(
        journal(&home, &["whoami"]),
        Err(CliError::BadSeedFile(_))
    ));
}

#[test]
fn help_and_unknown_commands() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("alice");
    assert!(journal(&home, &[]).unwrap().contains("usage"));
    assert!(journal(&home, &["help"]).unwrap().contains("usage"));
    let version = format!("journal {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(journal(&home, &["--version"]).unwrap(), version);
    assert!(matches!(journal(&home, &["fly"]), Err(CliError::Usage(_))));
    assert!(
        !home.exists(),
        "help, version and mistakes make nothing on disk"
    );
}

#[test]
fn a_seed_sealed_by_the_app_is_left_to_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alice");
    journal(&path, &["init"]).unwrap();
    let home = journal_daemon::Home::at(path.clone());
    let quick = journal_daemon::seed_store::Cost {
        memory_kib: 8,
        passes: 1,
        lanes: 1,
    };
    journal_daemon::seed_store::protect_plain_with(&home, "a long passphrase", quick).unwrap();
    let error = journal(&path, &["create", "RC"]).unwrap_err();
    assert!(matches!(error, CliError::SeedSealed), "{error}");
    assert!(journal(&path, &["init"]).is_err(), "init won't replace it");
}
