// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Importing an identity made on a website into the app (SPEC §4.4).

use std::fs;
use std::path::Path;

use journal_core::journal::{Admission, Knobs, PostRights};
use journal_core::{Id, SecretKey, Seed, next_root_hash, root_key};
use journal_daemon::devices::read_log;
use journal_daemon::error::DaemonError;
use journal_daemon::sign::now_ms;
use journal_daemon::web_import::{find, import};
use journal_daemon::web_signup::{self, SignupKeys, SignupSigned};
use journal_daemon::web_write::Prepared;
use journal_daemon::{Home, journals, known_peers, me, topics};

/// The browser's seed: its 24 words are what the person types.
fn browser_seed() -> Seed {
    Seed::from_bytes([1; 32])
}

fn sign(key: &SecretKey, prepared: &Prepared) -> Vec<u8> {
    let mut signed = prepared.envelope.clone();
    signed.extend_from_slice(key.sign_entry_id(&prepared.id).as_bytes());
    signed
}

fn new_home(dir: &Path) -> Home {
    let home = Home::at(dir.to_path_buf());
    home.make_folders().unwrap();
    home
}

/// A founder's open journal, where someone signed up on the web. Returns
/// the founder's home, the journal, and the web identity.
fn signed_up_on_the_web(dir: &Path) -> (Home, Id, Id) {
    let home = new_home(dir);
    let mut knobs = Knobs::defaults();
    knobs.admission = Admission::Open;
    let founder = Seed::from_bytes([7; 32]);
    let mut open = journals::create_with(&home, &founder, "Test", "", knobs, None).unwrap();
    topics::create_topic(&mut open.writer(), "Talk", "", PostRights::Members).unwrap();
    let journal = open.store.id();
    let peers = known_peers::load(&home, &journal).unwrap();
    let shared = journals::share(&home, open, peers).unwrap();
    let mut local = std::sync::Arc::into_inner(shared)
        .unwrap()
        .into_inner()
        .unwrap();

    let seed = browser_seed();
    let root = root_key(&seed, 0, 0);
    let device = SecretKey::from_bytes(&[101; 32]);
    let keys = SignupKeys {
        root: root.public_key(),
        next_root_hash: next_root_hash(&root_key(&seed, 0, 1).public_key()),
        device: device.public_key(),
    };
    let first = web_signup::prepare(&local, &keys, now_ms()).unwrap();
    let identity = first.inception.id;
    let admit = web_signup::prepare_admit(&local, &identity, &keys.device, None).unwrap();
    let signed = SignupSigned {
        inception: sign(&root, &first.inception),
        cert: sign(&root, &first.cert),
        admit: sign(&device, &admit),
    };
    web_signup::hand_in(&mut local, &signed, now_ms()).unwrap();
    (home, journal, identity)
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for item in fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        let path = item.path();
        if path.is_dir() {
            copy_all(&path, &to.join(item.file_name()));
        } else {
            fs::copy(&path, to.join(item.file_name())).unwrap();
        }
    }
}

/// What following the journal would have fetched: the journal and the
/// identity logs, and a mark that we follow it.
fn as_followed(from: &Home, to: &Home, journal: &Id) {
    let source = journals::folder_for(from, journal);
    let target = journals::folder_for(to, journal);
    copy_all(&source, &target);
    // Ours, not the founder's: who we are here, and our own index.
    fs::remove_file(target.join("me")).unwrap();
    for item in fs::read_dir(&target).unwrap() {
        let path = item.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("index.")
        {
            fs::remove_file(path).unwrap();
        }
    }
    fs::create_dir_all(to.identities_dir()).unwrap();
    for log in fs::read_dir(from.identities_dir()).unwrap() {
        let log = log.unwrap();
        fs::copy(log.path(), to.identities_dir().join(log.file_name())).unwrap();
    }
    fs::write(target.join("follow"), "").unwrap();
}

#[test]
fn the_words_bring_the_web_identity_into_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (founder, journal, identity) = signed_up_on_the_web(&dir.path().join("founder"));
    let app = new_home(&dir.path().join("app"));
    as_followed(&founder, &app, &journal);
    let seed = browser_seed();

    let found = find(&app, &seed, &journal).unwrap();
    assert_eq!(found.identity, identity);
    assert_eq!(found.devices.len(), 1, "the browser");

    let mine = import(&app, &seed, &journal, &[], now_ms()).unwrap();
    assert_eq!(mine.id, identity);
    let (_, state) = read_log(&app, &mine).unwrap();
    assert_eq!(state.root, root_key(&seed, 0, 1).public_key(), "rotated");
    let browser = found.devices[0].key;
    let live = |key| {
        state
            .certs
            .iter()
            .any(|r| r.cert.device_pub == key && r.revoked.is_none())
    };
    assert!(live(mine.device.public_key()), "this computer has a cert");
    assert!(!live(browser), "the browser is turned off");

    // The journal is joined now, as the same person.
    assert!(!journals::folder_for(&app, &journal).join("follow").exists());
    let open = journals::open(&app, "Test").unwrap();
    assert_eq!(open.me.id, identity);
    assert!(open.store.state().current().is_member(&identity));
}

#[test]
fn a_kept_browser_stays_on() {
    let dir = tempfile::tempdir().unwrap();
    let (founder, journal, _) = signed_up_on_the_web(&dir.path().join("founder"));
    let app = new_home(&dir.path().join("app"));
    as_followed(&founder, &app, &journal);
    let seed = browser_seed();
    let found = find(&app, &seed, &journal).unwrap();
    let keep = [found.devices[0].cert];
    let mine = import(&app, &seed, &journal, &keep, now_ms()).unwrap();
    let (_, state) = read_log(&app, &mine).unwrap();
    let browser = found.devices[0].key;
    assert!(
        state
            .certs
            .iter()
            .any(|r| r.cert.device_pub == browser && r.revoked.is_none())
    );
}

#[test]
fn other_words_find_nobody_and_a_used_app_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (founder, journal, _) = signed_up_on_the_web(&dir.path().join("founder"));
    let app = new_home(&dir.path().join("app"));
    as_followed(&founder, &app, &journal);
    let wrong = Seed::from_bytes([2; 32]);
    let found = find(&app, &wrong, &journal);
    assert!(matches!(found, Err(DaemonError::NotAMember)), "{found:?}");

    me::new_identity(&app, &Seed::from_bytes([3; 32])).unwrap();
    let went = import(&app, &browser_seed(), &journal, &[], now_ms());
    assert!(
        matches!(went, Err(DaemonError::HasIdentities)),
        "{:?}",
        went.err()
    );
}
