// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Signing up on the web: a new identity, its web cert, and its join, all
//! signed in the browser (SPEC §4.4).

use journal_core::identity::{Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope};
use journal_core::journal::{Admission, JournalFacts, Knobs, PostRights};
use journal_core::{Id, SecretKey, Seed, next_root_hash, root_key};
use journal_daemon::error::DaemonError;
use journal_daemon::journals;
use journal_daemon::sign::{Draft, now_ms, seal_draft};
use journal_daemon::web_renew;
use journal_daemon::web_signup::{SignupKeys, SignupPrepared, SignupSigned, hand_in, prepare};
use journal_daemon::web_write::{self, HandedIn, Prepared, WebWrite};
use journal_daemon::write::draft_for;
use journal_daemon::{Home, known_peers, topics};
use journal_sync::session::Local;

struct Setup {
    _dir: tempfile::TempDir,
    home: Home,
}

fn journal(admission: Admission) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let mut knobs = Knobs::defaults();
    knobs.admission = admission;
    let seed = Seed::from_bytes([7; 32]);
    let mut open = journals::create_with(&home, &seed, "Test", "", knobs, None).unwrap();
    let rights = PostRights::Members;
    topics::create_topic(&mut open.writer(), "Talk", "", rights).unwrap();
    Setup { _dir: dir, home }
}

fn local(setup: &Setup) -> Local {
    let open = journals::open(&setup.home, "Test").unwrap();
    let id = open.store.id();
    let peers = known_peers::load(&setup.home, &id).unwrap();
    let shared = journals::share(&setup.home, open, peers).unwrap();
    std::sync::Arc::into_inner(shared)
        .unwrap()
        .into_inner()
        .unwrap()
}

/// What the browser holds: root key 0 of a new seed, and a device key.
struct Browser {
    root: SecretKey,
    device: SecretKey,
    next: Id,
}

fn browser(byte: u8) -> Browser {
    let seed = Seed::from_bytes([byte; 32]);
    Browser {
        root: root_key(&seed, 0, 0),
        device: SecretKey::from_bytes(&[byte.wrapping_add(100); 32]),
        next: next_root_hash(&root_key(&seed, 0, 1).public_key()),
    }
}

fn keys(browser: &Browser) -> SignupKeys {
    SignupKeys {
        root: browser.root.public_key(),
        next_root_hash: browser.next,
        device: browser.device.public_key(),
    }
}

fn sign(key: &SecretKey, prepared: &Prepared) -> Vec<u8> {
    let mut signed = prepared.envelope.clone();
    signed.extend_from_slice(key.sign_entry_id(&prepared.id).as_bytes());
    signed
}

fn signed(browser: &Browser, prepared: &SignupPrepared) -> SignupSigned {
    SignupSigned {
        inception: sign(&browser.root, &prepared.inception),
        cert: sign(&browser.root, &prepared.cert),
        admit: sign(&browser.device, &prepared.admit),
    }
}

#[test]
fn a_browser_signs_up_joins_and_can_post() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let prepared = prepare(&local, &keys(&me), now_ms()).unwrap();
    let (identity, went) = hand_in(&mut local, &signed(&me, &prepared), now_ms()).unwrap();
    assert_eq!(went, HandedIn::Shown);
    assert_eq!(identity, prepared.inception.id);
    assert!(local.identities.contains_key(&identity));
    assert!(local.store.state().current().is_member(&identity));

    // Its device key now writes as the new person.
    let topic = journal_daemon::read::topics(&local.store).unwrap()[0].id;
    let post = WebWrite::Post {
        topic,
        title: "Hi".to_string(),
        text: "First post".to_string(),
    };
    let key = me.device.public_key();
    let made = web_write::prepare(&local, &key, Some(prepared.admit.id), &post, now_ms()).unwrap();
    let went = web_write::hand_in(&mut local, &sign(&me.device, &made), made.body, now_ms());
    assert!(went.is_ok(), "{went:?}");
    assert_eq!(
        local.store.viewer().post(&made.id).unwrap().author,
        identity
    );

    // Kept on disk, so it is still there next time.
    drop(local);
    let again = self::local(&setup);
    assert!(again.identities.contains_key(&identity));
}

#[test]
fn only_a_journal_anyone_may_join() {
    let setup = journal(Admission::Invite);
    let local = local(&setup);
    let asked = prepare(&local, &keys(&browser(1)), now_ms());
    assert!(matches!(asked, Err(DaemonError::NeedsInvite)), "{asked:?}");
}

#[test]
fn signing_up_twice_is_refused() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let prepared = prepare(&local, &keys(&me), now_ms()).unwrap();
    hand_in(&mut local, &signed(&me, &prepared), now_ms()).unwrap();
    let asked = prepare(&local, &keys(&me), now_ms());
    assert!(matches!(asked, Err(DaemonError::AlreadyHere)), "{asked:?}");
    let went = hand_in(&mut local, &signed(&me, &prepared), now_ms());
    assert!(matches!(went, Err(DaemonError::AlreadyHere)), "{went:?}");

    // The same seed with a new device key, or a new seed with the old
    // device key, is still someone already here.
    let mut new_device = browser(1);
    new_device.device = SecretKey::from_bytes(&[55; 32]);
    let asked = prepare(&local, &keys(&new_device), now_ms());
    assert!(matches!(asked, Err(DaemonError::AlreadyHere)), "{asked:?}");
    let mut old_device = browser(3);
    old_device.device = SecretKey::from_bytes(&[101; 32]);
    let asked = prepare(&local, &keys(&old_device), now_ms());
    assert!(matches!(asked, Err(DaemonError::AlreadyHere)), "{asked:?}");
}

#[test]
fn a_mixed_up_set_is_refused_and_nothing_is_kept() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let other = browser(2);
    let mine = prepare(&local, &keys(&me), now_ms()).unwrap();
    let theirs = prepare(&local, &keys(&other), now_ms()).unwrap();
    let mut mixed = signed(&me, &mine);

    // A join by another device key than the cert names.
    mixed.admit = sign(&other.device, &theirs.admit);
    let went = hand_in(&mut local, &mixed, now_ms());
    assert!(matches!(went, Err(DaemonError::NotForWeb)), "{went:?}");

    // A join by the right person, but signed by a key the cert doesn't name.
    let facts = JournalFacts::MemberAdmit { invite: None };
    let identity = mine.inception.id;
    let stranger = other.device.public_key();
    let draft = draft_for(&local.store, identity, &stranger, &facts, None, None);
    let sealed = seal_draft(draft, stranger).unwrap();
    let envelope = sealed.envelope.encode().unwrap();
    let wrong_key = Prepared {
        id: Id::hash_of(&envelope),
        seq: 0,
        prev: None,
        envelope,
        body: None,
    };
    let mut stolen = signed(&me, &mine);
    stolen.admit = sign(&other.device, &wrong_key);
    let went = hand_in(&mut local, &stolen, now_ms());
    assert!(matches!(went, Err(DaemonError::NotForWeb)), "{went:?}");

    // A cert signed by a key that isn't the root.
    let mut forged = signed(&me, &mine);
    forged.cert = sign(&me.device, &mine.cert);
    let went = hand_in(&mut local, &forged, now_ms());
    assert!(went.is_err(), "{went:?}");

    // The inception where the cert should be.
    let mut twice = signed(&me, &mine);
    twice.cert = twice.inception.clone();
    let went = hand_in(&mut local, &twice, now_ms());
    assert!(matches!(went, Err(DaemonError::NotForWeb)), "{went:?}");

    let identity = mine.inception.id;
    assert!(!local.identities.contains_key(&identity));
    assert!(local.identity_store.entries(&identity).unwrap().is_empty());
}

#[test]
fn an_old_prepared_cert_runs_out_the_same() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let prepared = prepare(&local, &keys(&me), now_ms()).unwrap();
    // Handed in an hour later, the cert still ends no later than 30 days
    // from then, so it is taken.
    let later = now_ms() + 3600 * 1000;
    assert!(hand_in(&mut local, &signed(&me, &prepared), later).is_ok());
}

/// Sign up `me`; returns the identity and the end of its log (the cert).
fn signed_up(local: &mut Local, me: &Browser) -> (Id, Id, Id) {
    let prepared = prepare(local, &keys(me), now_ms()).unwrap();
    let (identity, _) = hand_in(local, &signed(me, &prepared), now_ms()).unwrap();
    (identity, prepared.cert.id, prepared.admit.id)
}

const DAY: u64 = 24 * 3600 * 1000;

#[test]
fn a_signed_up_browser_renews_its_cert_and_writes_past_the_old_end() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let (identity, cert, admit) = signed_up(&mut local, &me);
    let device = me.device.public_key();

    let later = now_ms() + 20 * DAY;
    let renewal = web_renew::prepare(&local, &identity, &device, cert, later).unwrap();
    assert_eq!((renewal.seq, renewal.prev), (2, Some(cert)));
    web_renew::hand_in(&mut local, &sign(&me.root, &renewal), later).unwrap();
    // Handed in again, as after a lost answer: fine, and nothing changes.
    web_renew::hand_in(&mut local, &sign(&me.root, &renewal), later).unwrap();
    assert_eq!(local.identity_store.entries(&identity).unwrap().len(), 3);

    // Past the first cert's 30 days, the new one still lets it write.
    let topic = journal_daemon::read::topics(&local.store).unwrap()[0].id;
    let post = WebWrite::Post {
        topic,
        title: "Still here".to_string(),
        text: "After renewing".to_string(),
    };
    let much_later = now_ms() + 40 * DAY;
    let made = web_write::prepare(&local, &device, Some(admit), &post, much_later).unwrap();
    let went = web_write::hand_in(&mut local, &sign(&me.device, &made), made.body, much_later);
    assert!(went.is_ok(), "{went:?}");

    // And the next renewal follows on from this one.
    let next = web_renew::prepare(&local, &identity, &device, renewal.id, much_later).unwrap();
    assert_eq!(next.seq, 3);
}

#[test]
fn a_renewal_must_follow_the_log_and_be_signed_by_the_root() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let (identity, cert, _) = signed_up(&mut local, &me);
    let device = me.device.public_key();

    let unknown = Id::hash_of(b"not in the log");
    let asked = web_renew::prepare(&local, &identity, &device, unknown, now_ms());
    assert!(matches!(asked, Err(DaemonError::SiteBehind)), "{asked:?}");
    let asked = web_renew::prepare(&local, &identity, &device, identity, now_ms());
    assert!(matches!(asked, Err(DaemonError::OutOfStep)), "{asked:?}");
    let stranger = SecretKey::from_bytes(&[77; 32]).public_key();
    let asked = web_renew::prepare(&local, &identity, &stranger, cert, now_ms());
    assert!(matches!(asked, Err(DaemonError::NotPaired)), "{asked:?}");

    // The device key can't renew its own cert: only the root signs certs.
    let renewal = web_renew::prepare(&local, &identity, &device, cert, now_ms()).unwrap();
    let forged = sign(&me.device, &renewal);
    assert!(web_renew::hand_in(&mut local, &forged, now_ms()).is_err());
    assert_eq!(local.identity_store.entries(&identity).unwrap().len(), 2);
}

#[test]
fn a_renewal_cannot_grant_more_than_the_old_cert() {
    let setup = journal(Admission::Open);
    let mut local = local(&setup);
    let me = browser(1);
    let (identity, cert, _) = signed_up(&mut local, &me);
    let mut with_moderate = journal_daemon::pairing::WEB_ACTIONS.to_vec();
    with_moderate.push(Action::Moderate);
    let web = journal_daemon::pairing::WEB_ACTIONS.to_vec();
    // More powers, or a whole year instead of 30 days.
    for (actions, days) in [(with_moderate, 30), (web, 365)] {
        let went = renew_with(&mut local, &me, identity, cert, actions, days);
        assert!(
            matches!(went, Err(DaemonError::NotForWeb)),
            "{days}: {went:?}"
        );
    }
    assert_eq!(local.identity_store.entries(&identity).unwrap().len(), 2);
}

/// A renewal signed by the root, with these actions and this many days.
fn renew_with(
    local: &mut Local,
    me: &Browser,
    identity: Id,
    cert: Id,
    actions: Vec<Action>,
    days: u64,
) -> Result<(), DaemonError> {
    let facts = IdentityFacts::DeviceCert(DeviceCert {
        device_pub: me.device.public_key(),
        kind: DeviceKind::Web,
        label: "web 1".to_string(),
        journals: JournalScope::All,
        actions,
        expires: now_ms() + days * DAY,
    });
    let draft = Draft {
        log: Some(identity),
        author: Some(identity),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: 2,
        prev: Some(cert),
        parents: vec![cert],
        words: None,
        not_before: now_ms(),
        time: None,
    };
    let sealed = seal_draft(draft, me.root.public_key()).unwrap();
    let envelope = sealed.envelope.encode().unwrap();
    let bigger = Prepared {
        id: Id::hash_of(&envelope),
        seq: 2,
        prev: Some(cert),
        envelope,
        body: None,
    };
    web_renew::hand_in(local, &sign(&me.root, &bigger), now_ms())
}
