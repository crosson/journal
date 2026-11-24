// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Your devices, and renewing their certs before they expire (SPEC §4.4).

use journal_core::Seed;
use journal_core::identity::{Action, build_identity, check_device};
use journal_daemon::devices::{self, RENEW_WITHIN_MS};
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, journals, me};
use journal_store::IdentityStore;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn home_with_journal() -> (tempfile::TempDir, Home, Seed, me::MyIdentity) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let open = journals::create(&home, &seed, "Test", false).unwrap();
    (dir, home, seed, open.me)
}

#[test]
fn a_new_identity_has_this_one_device_for_a_year() {
    let (_dir, home, _seed, mine) = home_with_journal();
    let found = devices::devices(&home, &mine).unwrap();
    assert_eq!(found.len(), 1);
    let this = &found[0];
    assert!(this.this_device && !this.revoked);
    assert_eq!((this.kind, this.label.as_str()), ("app", "device 1"));
    let days_left = (this.expires - now_ms()) / DAY_MS;
    assert!((363..=365).contains(&days_left), "{days_left}");
}

#[test]
fn only_certs_close_to_expiring_are_renewed() {
    let (_dir, home, seed, mine) = home_with_journal();
    let old = devices::expires(&home, &mine).unwrap().unwrap();
    assert!(
        devices::renew_due(&home, &seed, now_ms())
            .unwrap()
            .is_empty()
    );

    let later = old - RENEW_WITHIN_MS + DAY_MS;
    assert_eq!(devices::renew_due(&home, &seed, later).unwrap(), [mine.id]);
    let new = devices::expires(&home, &mine).unwrap().unwrap();
    assert!(new > old);
    assert_eq!(devices::renew_due(&home, &seed, later).unwrap(), []);

    let found = devices::devices(&home, &mine).unwrap();
    assert_eq!(found.len(), 1, "one device, with its newest cert");
    assert_eq!(found[0].expires, new);
}

#[test]
fn a_renewed_device_may_still_sign_after_the_old_cert_ran_out() {
    let (_dir, home, seed, mine) = home_with_journal();
    let old = devices::expires(&home, &mine).unwrap().unwrap();
    devices::renew(&home, &seed, &mine, old - DAY_MS).unwrap();
    let log = IdentityStore::open(&home.identities_dir())
        .unwrap()
        .entries(&mine.id)
        .unwrap();
    let state = build_identity(&mine.id, &log).unwrap();
    let journal = journals::list(&home).unwrap()[0].id;
    let key = mine.device.public_key();
    assert!(check_device(&state, &key, &journal, Action::Post, old + DAY_MS).is_ok());
}
