// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The pair page's question: a key's sigil, and whether it is paired yet
//! (SPEC §4.4).

mod support;

use journal_core::display::proquint_name;
use journal_core::{Id, PublicKey, SecretKey, Seed};
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::read::name_of;
use journal_daemon::sign::now_ms;
use journal_daemon::{journals, pairing, turn_off};
use journal_web::pages::pairing::check_key;
use serde_json::Value;
use support::*;

struct Setup {
    _dir: tempfile::TempDir,
    home: journal_daemon::Home,
    journal: Id,
    me: Id,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let open = new_journal(&home, "RC", "Planes");
    let (journal, me) = (open.store.id(), open.me.id);
    drop(open);
    Setup {
        _dir: dir,
        home,
        journal,
        me,
    }
}

fn browser() -> PublicKey {
    SecretKey::from_bytes(&[1; 32]).public_key()
}

fn pair(setup: &Setup) {
    let code = format!(
        "jrnl-pair:{}?key={}&site=x",
        id_to_hex(&setup.journal),
        to_hex(browser().as_bytes())
    );
    let seed = Seed::from_bytes([7; 32]);
    pairing::pair(&setup.home, &seed, &code, now_ms()).unwrap();
}

/// Open the journal as it is on disk now, and show it on a writing site.
fn site_now(setup: &Setup) -> std::sync::Arc<journal_web::pages::Site> {
    let open = journals::open(&setup.home, "RC").unwrap();
    site_writing(vec![shown(&setup.home, "RC", open)])
}

async fn check(setup: &Setup, key: &str) -> Value {
    let site = site_now(setup);
    let path = format!("GET /j/{}/key/{key}", id_to_hex(&setup.journal));
    let answer = ask(&site, &path).await;
    assert!(has_status(&answer, 200), "{answer}");
    assert!(answer.contains("application/json"));
    serde_json::from_str(body(&answer)).unwrap()
}

fn key_hex() -> String {
    to_hex(browser().as_bytes())
}

#[tokio::test]
async fn a_new_key_gets_its_picture_and_waits() {
    let setup = setup();
    let found = check(&setup, &key_hex()).await;
    assert_eq!(found["state"], "waiting");
    let key_id = Id::hash_of(browser().as_bytes());
    assert_eq!(found["key_name"], proquint_name(&key_id));
    assert!(
        found["key_sigil"]["cells"]
            .as_str()
            .unwrap()
            .starts_with('M')
    );
    assert!(found["person"].is_null());
}

#[tokio::test]
async fn after_the_yes_it_says_who_and_until_when() {
    let setup = setup();
    pair(&setup);
    let found = check(&setup, &key_hex()).await;
    assert_eq!(found["state"], "paired");
    assert_eq!(found["person"]["name"], name_of(&setup.me));
    assert_eq!(found["person"]["id"], id_to_hex(&setup.me));
    let days = (found["expires"].as_u64().unwrap() - now_ms()) / (24 * 3600 * 1000);
    assert!((28..=30).contains(&days), "{days}");
}

#[tokio::test]
async fn a_turned_off_key_says_so() {
    let setup = setup();
    pair(&setup);
    let me = journals::me_in(&setup.home, &setup.journal).unwrap();
    let seed = Seed::from_bytes([7; 32]);
    turn_off::turn_off(&setup.home, &seed, &me, &browser(), Vec::new()).unwrap();
    let found = check(&setup, &key_hex()).await;
    assert_eq!(found["state"], "turned_off");
    assert!(found["expires"].is_null());
}

#[test]
fn a_cert_past_its_end_has_run_out() {
    let setup = setup();
    pair(&setup);
    let site = site_now(&setup);
    let local = site.journals[0].local.lock().unwrap();
    let names = Default::default();
    let soon = check_key(&local, &names, &setup.journal, &browser(), now_ms());
    let later = check_key(
        &local,
        &names,
        &setup.journal,
        &browser(),
        soon.expires.unwrap() + 1,
    );
    assert_eq!((soon.state, later.state), ("paired", "ran_out"));
}

#[tokio::test]
async fn odd_keys_and_journals_are_not_found() {
    let setup = setup();
    let site = site_now(&setup);
    let journal = id_to_hex(&setup.journal);
    for key in [
        key_hex().to_uppercase(),
        key_hex()[2..].to_string(),
        "zz".repeat(32),
        format!("{}00", key_hex()),
    ] {
        let answer = ask(&site, &format!("GET /j/{journal}/key/{key}")).await;
        assert!(has_status(&answer, 404), "{key}");
    }
    let other = id_to_hex(&Id::hash_of(b"not shown here"));
    let answer = ask(&site, &format!("GET /j/{other}/key/{}", key_hex())).await;
    assert!(has_status(&answer, 404));
}

#[tokio::test]
async fn with_writing_off_there_is_no_such_page() {
    let setup = setup();
    let open = journals::open(&setup.home, "RC").unwrap();
    let off = site("", vec![shown(&setup.home, "RC", open)]);
    let path = format!("GET /j/{}/key/{}", id_to_hex(&setup.journal), key_hex());
    assert!(has_status(&ask(&off, &path).await, 404));
}
