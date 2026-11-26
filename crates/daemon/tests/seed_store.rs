// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The seed, sealed with a passphrase (SPEC §4.1).

use std::fs;

use journal_core::Seed;
use journal_daemon::seed_store::{self, Cost, SeedState};
use journal_daemon::{DaemonError, Home};

/// Cheap enough for tests; real seals use `Cost::NORMAL`.
const QUICK: Cost = Cost {
    memory_kib: 8,
    passes: 1,
    lanes: 1,
};

const PASS: &str = "correct horse battery";

fn home() -> (tempfile::TempDir, Home) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    (dir, home)
}

fn seed() -> Seed {
    Seed::from_bytes([9; 32])
}

fn sealed_text(home: &Home) -> String {
    fs::read_to_string(home.dir().join("seed.sealed")).unwrap()
}

fn write_sealed(home: &Home, text: &str) {
    fs::write(home.dir().join("seed.sealed"), text).unwrap();
}

#[test]
fn a_sealed_seed_opens_with_its_passphrase_only() {
    let (_dir, home) = home();
    assert_eq!(seed_store::seed_state(&home), SeedState::None);
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    assert_eq!(seed_store::seed_state(&home), SeedState::Sealed);
    let back = seed_store::unseal(&home, PASS).unwrap();
    assert_eq!(back.to_words(), seed().to_words());
    let wrong = seed_store::unseal(&home, "correct horse battery!");
    assert!(matches!(wrong, Err(DaemonError::WrongPassphrase)));
    assert!(
        !sealed_text(&home).contains(&seed().to_words()[..10]),
        "no plain words"
    );
}

#[test]
fn short_passphrases_are_refused() {
    let (_dir, home) = home();
    let short = seed_store::seal_with(&home, &seed(), "1234567", QUICK);
    assert!(matches!(short, Err(DaemonError::ShortPassphrase)));
    assert_eq!(seed_store::seed_state(&home), SeedState::None);
}

#[test]
fn a_changed_file_does_not_open() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    let good = sealed_text(&home);
    // A cheaper cost, a flipped byte in the seal, and a swapped salt.
    let cheaper = good.replace("m=8 t=1", "m=8 t=2");
    let sealed_line = good.lines().nth(4).unwrap();
    let last = sealed_line.chars().last().unwrap();
    let flipped_char = if last == '0' { '1' } else { '0' };
    let flipped = good.replace(
        sealed_line,
        &format!("{}{flipped_char}", &sealed_line[..sealed_line.len() - 1]),
    );
    let salt_line = good.lines().nth(2).unwrap();
    let salted = good.replace(salt_line, &format!("salt {}", "ab".repeat(16)));
    for changed in [cheaper, flipped, salted] {
        write_sealed(&home, &changed);
        let opened = seed_store::unseal(&home, PASS);
        assert!(
            matches!(opened, Err(DaemonError::WrongPassphrase)),
            "{changed}"
        );
    }
}

#[test]
fn a_damaged_or_greedy_file_is_refused_before_any_work() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    let good = sealed_text(&home);
    let greedy = good.replace("m=8 t=1 p=1", "m=99999999 t=1 p=1");
    let slow = good.replace("m=8 t=1 p=1", "m=8 t=500 p=1");
    let extra = format!("{good}more\n");
    for bad in [
        "".to_string(),
        "not a seed".to_string(),
        greedy,
        slow,
        extra,
        "x".repeat(5000),
    ] {
        write_sealed(&home, &bad);
        let opened = seed_store::unseal(&home, PASS);
        assert!(matches!(opened, Err(DaemonError::BadSeedFile)), "{bad:.40}");
    }
}

#[test]
fn the_cli_seed_can_be_protected() {
    let (_dir, home) = home();
    fs::write(home.dir().join("seed"), seed().to_words()).unwrap();
    assert_eq!(seed_store::seed_state(&home), SeedState::Plain);
    seed_store::protect_plain_with(&home, PASS, QUICK).unwrap();
    assert_eq!(seed_store::seed_state(&home), SeedState::Sealed);
    assert!(!home.dir().join("seed").exists(), "the plain file is gone");
    let back = seed_store::unseal(&home, PASS).unwrap();
    assert_eq!(back.to_words(), seed().to_words());
}

#[test]
fn a_short_passphrase_leaves_the_cli_seed_alone() {
    let (_dir, home) = home();
    fs::write(home.dir().join("seed"), seed().to_words()).unwrap();
    assert!(seed_store::protect_plain_with(&home, "short", QUICK).is_err());
    assert_eq!(seed_store::seed_state(&home), SeedState::Plain);
}

#[cfg(unix)]
#[test]
fn only_you_can_read_the_sealed_seed() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    let mode = fs::metadata(home.dir().join("seed.sealed"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0);
}

#[test]
fn the_normal_cost_is_strong() {
    const { assert!(Cost::NORMAL.memory_kib >= 64 * 1024) };
    const { assert!(Cost::NORMAL.passes >= 3) };
}

/// How long a real seal takes; run by hand:
/// cargo test -p journal-daemon --test seed_store time_a_real_seal -- --ignored --nocapture
#[test]
#[ignore]
fn time_a_real_seal() {
    let (_dir, home) = home();
    let start = std::time::Instant::now();
    seed_store::seal(&home, &seed(), PASS).unwrap();
    let sealed = start.elapsed();
    seed_store::unseal(&home, PASS).unwrap();
    eprintln!("seal {sealed:?}, unseal {:?}", start.elapsed() - sealed);
}

#[test]
fn your_words_reset_a_forgotten_passphrase() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    journal_daemon::me::new_identity(&home, &seed()).unwrap();
    let words = seed().to_words();
    seed_store::reset_passphrase_with(&home, &words, "a brand new passphrase", QUICK).unwrap();
    let back = seed_store::unseal(&home, "a brand new passphrase").unwrap();
    assert_eq!(back.to_words(), words);
    assert!(matches!(
        seed_store::unseal(&home, PASS),
        Err(DaemonError::WrongPassphrase)
    ));
}

#[test]
fn someone_elses_words_cannot_reset_it() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    journal_daemon::me::new_identity(&home, &seed()).unwrap();
    let other = Seed::from_bytes([4; 32]).to_words();
    let reset = seed_store::reset_passphrase_with(&home, &other, "a brand new passphrase", QUICK);
    assert!(matches!(reset, Err(DaemonError::WrongWords)));
    assert!(
        seed_store::unseal(&home, PASS).is_ok(),
        "the old one still works"
    );
    let typo =
        seed_store::reset_passphrase_with(&home, "not words", "a brand new passphrase", QUICK);
    assert!(matches!(typo, Err(DaemonError::WrongWords)));
}

#[test]
fn with_no_identities_yet_any_seed_will_do() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), PASS, QUICK).unwrap();
    let other = Seed::from_bytes([4; 32]).to_words();
    seed_store::reset_passphrase_with(&home, &other, "a brand new passphrase", QUICK).unwrap();
    let back = seed_store::unseal(&home, "a brand new passphrase").unwrap();
    assert_eq!(back.to_words(), other);
}

#[test]
fn you_can_change_your_passphrase() {
    let (_dir, home) = home();
    seed_store::seal_with(&home, &seed(), "old passphrase", QUICK).unwrap();
    let wrong = seed_store::change_passphrase_with(&home, "not it at all", "new passphrase", QUICK);
    assert!(wrong.is_err());
    assert!(
        seed_store::unseal(&home, "old passphrase").is_ok(),
        "nothing changed"
    );

    seed_store::change_passphrase_with(&home, "old passphrase", "new passphrase", QUICK).unwrap();
    assert!(seed_store::unseal(&home, "old passphrase").is_err());
    let opened = seed_store::unseal(&home, "new passphrase").unwrap();
    assert_eq!(opened.to_words(), seed().to_words());
}
