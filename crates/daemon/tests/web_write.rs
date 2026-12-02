// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A paired browser posts: the gateway seals, the browser signs, the
//! gateway takes it back (SPEC §4.4).

use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights};
use journal_core::registry::topic_words_key;
use journal_core::{Id, PublicKey, SecretKey, Seed};
use journal_daemon::error::DaemonError;
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::sign::now_ms;
use journal_daemon::sign::seal_draft;
use journal_daemon::web_write::{HandedIn, Prepared, WebWrite, hand_in, prepare};
use journal_daemon::write::{draft_for, write_entry};
use journal_daemon::{Home, known_peers, pairing, turn_off};
use journal_sync::session::Local;

struct Setup {
    _dir: tempfile::TempDir,
    home: Home,
    seed: Seed,
    topic: Id,
    browser: SecretKey,
    /// The founder's app key: not a web key.
    app: PublicKey,
}

fn paired() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let mut open = journals::create(&home, &seed, "Test", false).unwrap();
    let topic = make_topic(&mut open);
    let app = open.me.device.public_key();
    let browser = SecretKey::from_bytes(&[1; 32]);
    let code = format!(
        "jrnl-pair:{}?key={}&site=x",
        id_to_hex(&open.store.id()),
        to_hex(browser.public_key().as_bytes())
    );
    drop(open);
    pairing::pair(&home, &seed, &code, now_ms()).unwrap();
    Setup {
        _dir: dir,
        home,
        seed,
        topic,
        browser,
        app,
    }
}

fn make_topic(open: &mut OpenJournal) -> Id {
    let words = Value::Map(vec![
        (
            Value::Uint(topic_words_key::TITLE),
            Value::Text("Talk".into()),
        ),
        (
            Value::Uint(topic_words_key::DESCRIPTION),
            Value::Text(String::new()),
        ),
        (Value::Uint(topic_words_key::ORDER), Value::Uint(0)),
    ]);
    let facts = JournalFacts::TopicCreate {
        post_rights: PostRights::Members,
    };
    write_entry(open, &facts, Some(words)).unwrap()
}

/// The journal as a gateway holds it, with the identity log as it is now.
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

fn post(setup: &Setup, title: &str) -> WebWrite {
    WebWrite::Post {
        topic: setup.topic,
        title: title.to_string(),
        text: "Hello from a browser".to_string(),
    }
}

/// What the browser does: sign the ID, put the signature after the entry.
fn sign(key: &SecretKey, prepared: &Prepared) -> Vec<u8> {
    let mut signed = prepared.envelope.clone();
    signed.extend_from_slice(key.sign_entry_id(&prepared.id).as_bytes());
    signed
}

fn post_as_browser(setup: &Setup, local: &mut Local, last: Option<Id>, title: &str) -> Id {
    let key = setup.browser.public_key();
    let prepared = prepare(local, &key, last, &post(setup, title), now_ms()).unwrap();
    let signed = sign(&setup.browser, &prepared);
    let went = hand_in(local, &signed, prepared.body.clone(), now_ms()).unwrap();
    assert_eq!(went, HandedIn::Shown);
    prepared.id
}

#[test]
fn a_paired_browser_posts_and_its_chain_goes_on() {
    let setup = paired();
    let mut local = local(&setup);
    let first = post_as_browser(&setup, &mut local, None, "First");
    let shown = local.store.viewer().post(&first).unwrap();
    assert_eq!(shown.title, "First");

    let key = setup.browser.public_key();
    let next = prepare(&local, &key, Some(first), &post(&setup, "Second"), now_ms()).unwrap();
    assert_eq!((next.seq, next.prev), (1, Some(first)));
    assert_eq!(next.id, Id::hash_of(&next.envelope));
    let comment = WebWrite::Comment {
        post: first,
        text: "And a comment".to_string(),
    };
    let reply = prepare(&local, &key, Some(first), &comment, now_ms()).unwrap();
    let signed = sign(&setup.browser, &reply);
    assert_eq!(
        hand_in(&mut local, &signed, reply.body, now_ms()).unwrap(),
        HandedIn::Shown
    );
    assert!(local.store.viewer().comment(&reply.id).is_some());
}

#[test]
fn it_must_start_where_the_browser_left_off() {
    let setup = paired();
    let mut local = local(&setup);
    let key = setup.browser.public_key();
    let first = post_as_browser(&setup, &mut local, None, "First");
    let write = post(&setup, "Again");
    let forgot = prepare(&local, &key, None, &write, now_ms());
    assert!(matches!(forgot, Err(DaemonError::OutOfStep)), "{forgot:?}");
    let unknown = Some(Id::hash_of(b"an entry this site never saw"));
    let behind = prepare(&local, &key, unknown, &write, now_ms());
    assert!(matches!(behind, Err(DaemonError::SiteBehind)), "{behind:?}");
    assert!(prepare(&local, &key, Some(first), &write, now_ms()).is_ok());
}

#[test]
fn only_a_paired_web_key_may_write() {
    let setup = paired();
    let mut local = local(&setup);
    let stranger = SecretKey::from_bytes(&[2; 32]).public_key();
    let asked = prepare(&local, &stranger, None, &post(&setup, "x"), now_ms());
    assert!(matches!(asked, Err(DaemonError::NotPaired)), "{asked:?}");

    // The app's own key may post, but not through a web page.
    let asked = prepare(&local, &setup.app, None, &post(&setup, "x"), now_ms());
    assert!(matches!(asked, Err(DaemonError::NotPaired)), "{asked:?}");

    // An entry sealed for the browser but signed by another key.
    let key = setup.browser.public_key();
    let prepared = prepare(&local, &key, None, &post(&setup, "x"), now_ms()).unwrap();
    let forged = sign(&SecretKey::from_bytes(&[2; 32]), &prepared);
    let went = hand_in(&mut local, &forged, prepared.body.clone(), now_ms());
    assert!(matches!(went, Err(DaemonError::Entry(_))), "{went:?}");
}

#[test]
fn the_body_must_be_the_one_it_was_sealed_with() {
    let setup = paired();
    let mut local = local(&setup);
    let key = setup.browser.public_key();
    let prepared = prepare(&local, &key, None, &post(&setup, "x"), now_ms()).unwrap();
    let signed = sign(&setup.browser, &prepared);
    let mut other = prepared.body.clone().unwrap();
    *other.last_mut().unwrap() ^= 1;
    for body in [Some(other), None] {
        let went = hand_in(&mut local, &signed, body, now_ms());
        assert!(matches!(went, Err(DaemonError::NotForWeb)), "{went:?}");
    }
}

#[test]
fn bad_words_and_missing_posts_are_refused_before_signing() {
    let setup = paired();
    let local = local(&setup);
    let key = setup.browser.public_key();
    let long = post(&setup, &"t".repeat(500));
    assert!(matches!(
        prepare(&local, &key, None, &long, now_ms()),
        Err(DaemonError::Refused(_))
    ));
    let nowhere = WebWrite::Comment {
        post: Id::hash_of(b"no such post"),
        text: "hi".to_string(),
    };
    assert!(matches!(
        prepare(&local, &key, None, &nowhere, now_ms()),
        Err(DaemonError::NoSuchPost)
    ));
    let no_topic = WebWrite::Post {
        topic: Id::hash_of(b"no such topic"),
        title: "x".to_string(),
        text: "y".to_string(),
    };
    assert!(matches!(
        prepare(&local, &key, None, &no_topic, now_ms()),
        Err(DaemonError::NoSuchTopic)
    ));
}

#[test]
fn a_turned_off_or_run_out_browser_cannot_write() {
    let setup = paired();
    let key = setup.browser.public_key();
    let later = now_ms() + 31 * 24 * 3600 * 1000;
    let asked = prepare(&local(&setup), &key, None, &post(&setup, "x"), later);
    assert!(matches!(asked, Err(DaemonError::NotPaired)), "{asked:?}");

    let journal = local(&setup).store.id();
    let me = journals::me_in(&setup.home, &journal).unwrap();
    turn_off::turn_off(&setup.home, &setup.seed, &me, &key, Vec::new()).unwrap();
    let asked = prepare(&local(&setup), &key, None, &post(&setup, "x"), now_ms());
    assert!(matches!(asked, Err(DaemonError::NotPaired)), "{asked:?}");
}

#[test]
fn a_browser_writes_only_for_whoever_paired_it() {
    let setup = paired();
    let mut local = local(&setup);
    let key = setup.browser.public_key();
    let facts = JournalFacts::PostCreate { topic: setup.topic };
    let words = journal_daemon::content::post_words("x", "y", &[]);
    let someone = Id::hash_of(b"someone else");
    let draft = draft_for(&local.store, someone, &key, &facts, Some(words), None);
    let sealed = seal_draft(draft, key).unwrap();
    let envelope = sealed.envelope.encode().unwrap();
    let prepared = Prepared {
        id: Id::hash_of(&envelope),
        seq: 0,
        prev: None,
        envelope,
        body: sealed.body,
    };
    let signed = sign(&setup.browser, &prepared);
    let went = hand_in(&mut local, &signed, prepared.body, now_ms());
    assert!(matches!(went, Err(DaemonError::NotPaired)), "{went:?}");
}
