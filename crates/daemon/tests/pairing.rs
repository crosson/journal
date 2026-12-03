// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Pairing a browser from the app (SPEC §4.4).

use journal_core::display::{proquint_name, sigil};
use journal_core::identity::{Action, build_identity, check_device};
use journal_core::{Id, PublicKey, SecretKey, Seed};
use journal_daemon::error::DaemonError;
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::pairing::{self, WEB_CERT_MS};
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, devices, journals, me};
use journal_store::IdentityStore;

fn home_with_journal() -> (tempfile::TempDir, Home, Seed, Id, me::MyIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let open = journals::create(&home, &seed, "Test", false).unwrap();
    (dir, home, seed, open.store.id(), open.me)
}

fn browser_key(n: u8) -> PublicKey {
    SecretKey::from_bytes(&[n; 32]).public_key()
}

fn code_for(journal: &Id, key: &PublicKey) -> String {
    format!(
        "jrnl-pair:{}?key={}&site=My%20Mirror",
        id_to_hex(journal),
        to_hex(key.as_bytes())
    )
}

fn reason(result: Result<impl std::fmt::Debug, DaemonError>) -> &'static str {
    match result {
        Err(DaemonError::BadPairCode(why)) => why,
        other => panic!("expected a bad code, got {other:?}"),
    }
}

#[test]
fn preview_shows_what_the_code_claims() {
    let (_dir, home, _seed, journal, _me) = home_with_journal();
    let key = browser_key(1);
    let shown = pairing::preview(&home, &code_for(&journal, &key)).unwrap();
    assert_eq!(shown.journal, journal);
    assert_eq!(shown.journal_name, "Test");
    assert_eq!(shown.site, "My Mirror");
    let key_id = Id::hash_of(key.as_bytes());
    assert_eq!(shown.key_name, proquint_name(&key_id));
    assert_eq!(shown.key_sigil, sigil(&key_id));
}

#[test]
fn a_paired_browser_may_post_here_only_for_30_days() {
    let (_dir, home, seed, journal, mine) = home_with_journal();
    let key = browser_key(1);
    let now = now_ms();
    pairing::pair(&home, &seed, &code_for(&journal, &key), now).unwrap();

    let log = IdentityStore::open(&home.identities_dir())
        .unwrap()
        .entries(&mine.id)
        .unwrap();
    let state = build_identity(&mine.id, &log).unwrap();
    let ok = |action, journal: &Id, when| check_device(&state, &key, journal, action, when).is_ok();
    for action in [
        Action::Post,
        Action::Comment,
        Action::Star,
        Action::Edit,
        Action::Delete,
    ] {
        assert!(ok(action, &journal, now + 1), "{action:?}");
    }
    assert!(!ok(Action::Moderate, &journal, now + 1));
    assert!(!ok(Action::Post, &Id::hash_of(b"another journal"), now + 1));
    assert!(!ok(Action::Post, &journal, now + WEB_CERT_MS + 1));
}

#[test]
fn browsers_are_listed_as_web_1_web_2_with_their_site() {
    let (_dir, home, seed, journal, mine) = home_with_journal();
    for n in [1, 2] {
        pairing::pair(&home, &seed, &code_for(&journal, &browser_key(n)), now_ms()).unwrap();
    }
    let found = devices::devices(&home, &mine).unwrap();
    let labels: Vec<_> = found.iter().map(|d| (d.kind, d.label.as_str())).collect();
    assert_eq!(
        labels,
        [("app", "device 1"), ("web", "web 1"), ("web", "web 2")]
    );
    let sites: Vec<_> = found.iter().map(|d| d.site.as_deref()).collect();
    assert_eq!(sites, [None, Some("My Mirror"), Some("My Mirror")]);
    assert_eq!(
        pairing::site_of(&home, &browser_key(2)).unwrap().as_deref(),
        Some("My Mirror")
    );
    assert_eq!(pairing::site_of(&home, &browser_key(9)).unwrap(), None);
}

#[test]
fn refuses_a_key_you_already_have() {
    let (_dir, home, seed, journal, mine) = home_with_journal();
    let code = code_for(&journal, &browser_key(1));
    pairing::pair(&home, &seed, &code, now_ms()).unwrap();
    let again = "that key is already one of your devices";
    assert_eq!(reason(pairing::preview(&home, &code)), again);
    assert_eq!(reason(pairing::pair(&home, &seed, &code, now_ms())), again);
    let this_computer = code_for(&journal, &mine.device.public_key());
    assert_eq!(reason(pairing::preview(&home, &this_computer)), again);
}

#[test]
fn refuses_a_journal_you_are_not_in() {
    let (_dir, home, seed, _journal, _me) = home_with_journal();
    let code = code_for(&Id::hash_of(b"someone else's"), &browser_key(1));
    let not_in = "you aren't in that journal";
    assert_eq!(reason(pairing::preview(&home, &code)), not_in);
    assert_eq!(reason(pairing::pair(&home, &seed, &code, now_ms())), not_in);
    assert_eq!(pairing::site_of(&home, &browser_key(1)).unwrap(), None);
}
