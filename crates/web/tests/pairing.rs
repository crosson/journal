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
    let shared = site.journals()[0].local.clone();
    let local = shared.lock().unwrap();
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

fn csp(answer: &str) -> String {
    answer
        .lines()
        .find(|line| line.to_lowercase().starts_with("content-security-policy:"))
        .unwrap_or("")
        .to_string()
}

/// A writing site with an ad in every slot.
fn site_with_everything(setup: &Setup) -> std::sync::Arc<journal_web::pages::Site> {
    let open = journals::open(&setup.home, "RC").unwrap();
    let ads = journal_web::ads::Ads {
        top: "<p>top ad</p>".into(),
        side: "<p>side ad</p>".into(),
        bottom: "<p>bottom ad</p>".into(),
    };
    let mut site = journal_web::pages::Site::new(
        "Cliff's <b>Forum</b>",
        "",
        vec![shown(&setup.home, "RC", open)],
        journal_web::look::Look::default(),
        ads,
    );
    site.writing = journal_web::settings::Writing::Paired;
    std::sync::Arc::new(site)
}

#[tokio::test]
async fn the_pair_page_runs_our_script_and_has_no_ads() {
    let setup = setup();
    let site = site_with_everything(&setup);
    let journal = id_to_hex(&setup.journal);
    let answer = ask(&site, &format!("GET /j/{journal}/pair")).await;
    assert!(has_status(&answer, 200), "{answer}");
    let policy = csp(&answer);
    assert!(policy.contains("script-src 'self'") && policy.contains("connect-src 'self'"));
    assert!(policy.contains("default-src 'none'"), "{policy}");
    assert!(!answer.contains("<iframe"), "no ads while pairing");
    assert!(answer.to_lowercase().contains("x-robots-tag: noindex"));
    assert!(answer.contains("<script type=\"module\" src=\"/web.js\"></script>"));
    assert!(answer.contains(&format!("data-journal=\"{journal}\"")));
    assert!(
        answer.contains("data-site=\"Cliff&#39;s &lt;b&gt;Forum&lt;/b&gt;\""),
        "{answer}"
    );
    assert!(!answer.contains("<script>"), "no inline scripts");

    let script = ask(&site, "GET /web.js").await;
    assert!(has_status(&script, 200));
    assert!(script.contains("text/javascript"));
    assert!(script.contains("generateKey"));
}

#[tokio::test]
async fn only_the_pair_page_may_run_scripts() {
    let setup = setup();
    let site = site_with_everything(&setup);
    let journal = id_to_hex(&setup.journal);
    let answer = ask(&site, &format!("GET /j/{journal}")).await;
    assert!(answer.contains(&format!("href=\"/j/{journal}/pair\"")));
    assert!(!csp(&answer).contains("script-src"), "{}", csp(&answer));
    assert!(!answer.contains("<script"));
}

#[tokio::test]
async fn with_writing_off_there_is_no_pairing_at_all() {
    let setup = setup();
    let open = journals::open(&setup.home, "RC").unwrap();
    let off = site("", vec![shown(&setup.home, "RC", open)]);
    let journal = id_to_hex(&setup.journal);
    assert!(has_status(
        &ask(&off, &format!("GET /j/{journal}/pair")).await,
        404
    ));
    assert!(has_status(&ask(&off, "GET /web.js").await, 404));
    let page = ask(&off, &format!("GET /j/{journal}")).await;
    assert!(!page.contains("/pair"));
}
