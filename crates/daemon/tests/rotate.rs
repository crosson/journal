// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Rotating to the next root key (SPEC §4.1, §4.6).

use journal_core::{Seed, next_root_hash, root_key};
use journal_daemon::devices::{read_log, renew};
use journal_daemon::rotate::rotate;
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, journals, me};

fn setup() -> (tempfile::TempDir, Home, Seed) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    journals::create(&home, &seed, "Test", false).unwrap();
    (dir, home, seed)
}

#[test]
fn a_rotation_moves_to_the_next_root_and_signing_goes_on() {
    let (_dir, home, seed) = setup();
    let me = me::list(&home).unwrap().remove(0);
    let (_, before) = read_log(&home, &me).unwrap();
    assert_eq!(before.root, root_key(&seed, me.branch, 0).public_key());

    let rotation = rotate(&home, &seed, &me).unwrap();
    let (_, after) = read_log(&home, &me).unwrap();
    assert_eq!(after.head, rotation);
    assert_eq!(after.root, root_key(&seed, me.branch, 1).public_key());
    let promised = next_root_hash(&root_key(&seed, me.branch, 2).public_key());
    assert_eq!(after.next_root_hash, promised);

    // The new root signs from now on: a renewal goes on the end of the log.
    let renewal = renew(&home, &seed, &me, now_ms()).unwrap();
    assert_eq!(read_log(&home, &me).unwrap().1.head, renewal);

    rotate(&home, &seed, &me).unwrap();
    let (_, twice) = read_log(&home, &me).unwrap();
    assert_eq!(twice.root, root_key(&seed, me.branch, 2).public_key());
}

#[test]
fn certs_outlive_a_rotation() {
    let (_dir, home, seed) = setup();
    let me = me::list(&home).unwrap().remove(0);
    let device = me.device.public_key();
    rotate(&home, &seed, &me).unwrap();
    let (_, after) = read_log(&home, &me).unwrap();
    let live = after
        .certs
        .iter()
        .any(|record| record.cert.device_pub == device && record.revoked.is_none());
    assert!(live, "this computer's cert still counts");
}

#[test]
fn another_seed_cannot_rotate_it() {
    let (_dir, home, _seed) = setup();
    let me = me::list(&home).unwrap().remove(0);
    let other = Seed::from_bytes([8; 32]);
    assert!(rotate(&home, &other, &me).is_err());
    let (_, after) = read_log(&home, &me).unwrap();
    assert_eq!(after.head_seq, 1, "nothing was added");
}
