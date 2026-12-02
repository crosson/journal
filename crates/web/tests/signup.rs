// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Signing up from the web (SPEC §4.4): the site seals a new identity,
//! its cert, and its join; Rust signs here, as the browser's script does.

mod support;

use std::sync::Arc;

use journal_core::journal::{Admission, Knobs, PostRights};
use journal_core::{Id, SecretKey, Seed, next_root_hash, root_key};
use journal_daemon::hex::{id_from_hex, id_to_hex, to_hex};
use journal_daemon::{journals, topics};
use journal_web::ads::Ads;
use journal_web::hourly::HourlyCap;
use journal_web::look::Look;
use journal_web::pages::Site;
use journal_web::settings::Writing;
use serde_json::{Value, json};
use support::writer::{ORIGIN, answer_json};
use support::*;

struct Open {
    _dir: tempfile::TempDir,
    journal: Id,
    topic: Id,
    site: Arc<Site>,
}

fn open_journal(admission: Admission, writing: Writing) -> Open {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let mut knobs = Knobs::defaults();
    knobs.admission = admission;
    let seed = Seed::from_bytes([7; 32]);
    let mut open = journals::create_with(&home, &seed, "RC", "Planes", knobs, None).unwrap();
    let rights = PostRights::Members;
    let topic = topics::create_topic(&mut open.writer(), "Talk", "", rights).unwrap();
    let journal = open.store.id();
    let shown = shown(&home, "RC", open);
    let mut site = Site::new("Forum", "", vec![shown], Look::default(), Ads::default());
    site.writing = writing;
    site.public = ORIGIN.to_string();
    Open {
        _dir: dir,
        journal,
        topic,
        site: Arc::new(site),
    }
}

struct Browser {
    root: SecretKey,
    next: Id,
    device: SecretKey,
}

fn browser(byte: u8) -> Browser {
    let seed = Seed::from_bytes([byte; 32]);
    Browser {
        root: root_key(&seed, 0, 0),
        next: next_root_hash(&root_key(&seed, 0, 1).public_key()),
        device: SecretKey::from_bytes(&[byte.wrapping_add(100); 32]),
    }
}

async fn post(open: &Open, what: &str, body: &Value) -> String {
    let path = format!("POST /j/{}/{what}", id_to_hex(&open.journal));
    let headers = [("Origin", ORIGIN), ("Content-Type", "application/json")];
    send(
        &open.site,
        &path,
        &headers,
        &body.to_string(),
        Default::default(),
    )
    .await
}

fn keys(me: &Browser) -> Value {
    json!({
        "root": to_hex(me.root.public_key().as_bytes()),
        "next_root_hash": id_to_hex(&me.next),
        "device": to_hex(me.device.public_key().as_bytes()),
    })
}

fn sign(key: &SecretKey, part: &Value) -> String {
    let id = id_from_hex(part["id"].as_str().unwrap()).unwrap();
    let signature = key.sign_entry_id(&id);
    format!(
        "{}{}",
        part["entry"].as_str().unwrap(),
        to_hex(signature.as_bytes())
    )
}

/// Prepare, sign, and join. Returns the join's answer.
async fn sign_up(open: &Open, me: &Browser) -> (String, Value) {
    let answer = post(open, "signup", &keys(me)).await;
    assert!(has_status(&answer, 200), "{answer}");
    let made = answer_json(&answer);
    let signed = json!({
        "inception": sign(&me.root, &made["inception"]),
        "cert": sign(&me.root, &made["cert"]),
        "admit": sign(&me.device, &made["admit"]),
    });
    (post(open, "join", &signed).await, made)
}

#[tokio::test]
async fn a_newcomer_signs_up_and_posts() {
    let open = open_journal(Admission::Open, Writing::Anyone);
    let me = browser(1);
    let (answer, made) = sign_up(&open, &me).await;
    assert!(has_status(&answer, 200), "{answer}");
    let joined = answer_json(&answer);
    assert_eq!(joined["identity"], made["inception"]["id"]);
    assert_eq!(joined["held"], false);
    assert_eq!(
        (
            made["admit"]["seq"].as_u64(),
            made["admit"]["prev"].is_null()
        ),
        (Some(0), true)
    );

    let words = json!({
        "key": to_hex(me.device.public_key().as_bytes()),
        "last": made["admit"]["id"],
        "topic": id_to_hex(&open.topic),
        "title": "Hello",
        "text": "From a newcomer",
    });
    let answer = post(&open, "prepare", &words).await;
    assert!(has_status(&answer, 200), "{answer}");
    let prepared = answer_json(&answer);
    let hand = json!({ "entry": sign(&me.device, &prepared), "body": prepared["body"] });
    let answer = post(&open, "send", &hand).await;
    assert!(has_status(&answer, 200), "{answer}");
    // A newcomer is on probation: the post waits for a moderator, and held
    // words never show on the web (SPEC §3).
    assert_eq!(answer_json(&answer)["held"], true, "{answer}");
    let path = format!(
        "GET /j/{}/p/{}",
        id_to_hex(&open.journal),
        prepared["id"].as_str().unwrap()
    );
    assert!(!ask(&open.site, &path).await.contains("From a newcomer"));
}

#[tokio::test]
async fn sign_up_needs_writing_anyone_and_an_open_journal() {
    let paired = open_journal(Admission::Open, Writing::Paired);
    for what in ["signup", "join"] {
        let answer = post(&paired, what, &keys(&browser(1))).await;
        assert!(has_status(&answer, 404), "{what}: {answer}");
    }
    let invite = open_journal(Admission::Invite, Writing::Anyone);
    let answer = post(&invite, "signup", &keys(&browser(1))).await;
    assert!(has_status(&answer, 422), "{answer}");
    assert!(answer.contains("needs an invite"), "{answer}");
}

#[tokio::test]
async fn the_same_keys_cannot_sign_up_twice() {
    let open = open_journal(Admission::Open, Writing::Anyone);
    let me = browser(1);
    let (answer, _) = sign_up(&open, &me).await;
    assert!(has_status(&answer, 200), "{answer}");
    let again = post(&open, "signup", &keys(&me)).await;
    assert!(has_status(&again, 422), "{again}");
    assert_eq!(answer_json(&again)["code"], "refused");
}

#[tokio::test]
async fn odd_sign_ups_are_refused() {
    let open = open_journal(Admission::Open, Writing::Anyone);
    let mut wrong = keys(&browser(1));
    wrong["next_root_hash"] = json!("zz");
    for odd in [
        wrong,
        json!({}),
        json!({ "root": "00", "next_root_hash": "00", "device": "00", "x": 1 }),
    ] {
        let answer = post(&open, "signup", &odd).await;
        assert!(has_status(&answer, 400), "{odd}: {answer}");
    }
    let answer = post(
        &open,
        "join",
        &json!({ "inception": "00", "cert": "00", "admit": "00" }),
    )
    .await;
    assert!(
        has_status(&answer, 422) || has_status(&answer, 400),
        "{answer}"
    );
}

#[tokio::test]
async fn sign_ups_are_capped_each_hour() {
    let mut open = open_journal(Admission::Open, Writing::Anyone);
    let site = Arc::get_mut(&mut open.site).unwrap();
    site.signups = HourlyCap::new(100, 1);
    let (answer, _) = sign_up(&open, &browser(1)).await;
    assert!(has_status(&answer, 200), "{answer}");
    let (answer, _) = sign_up(&open, &browser(2)).await;
    assert!(has_status(&answer, 429), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "busy");
}

#[tokio::test]
async fn the_sign_up_page_runs_our_script_and_has_no_ads() {
    let mut open = open_journal(Admission::Open, Writing::Anyone);
    Arc::get_mut(&mut open.site).unwrap().ads.top = "<p>top ad</p>".into();
    let journal = id_to_hex(&open.journal);
    let page = ask(&open.site, &format!("GET /j/{journal}/signup")).await;
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("script-src 'self'"));
    assert!(page.contains("<script type=\"module\" src=\"/js/signup.js\"></script>"));
    assert!(!page.contains("<iframe"), "no ads on sign-up pages");
    assert!(page.to_lowercase().contains("x-robots-tag: noindex"));
    assert!(page.contains("Make my 24 words") && page.contains("I've saved them"));
    assert!(page.contains("can't show them again"));

    let head = ask(&open.site, &format!("GET /j/{journal}")).await;
    assert!(
        head.contains(&format!("href=\"/j/{journal}/signup\">Sign up</a>")),
        "{head}"
    );
    let script = ask(&open.site, "GET /js/signup.js").await;
    assert!(has_status(&script, 200));
}

#[tokio::test]
async fn an_invite_only_journal_says_so_and_paired_sites_have_no_sign_up() {
    let invite = open_journal(Admission::Invite, Writing::Anyone);
    let journal = id_to_hex(&invite.journal);
    let page = ask(&invite.site, &format!("GET /j/{journal}/signup")).await;
    assert!(has_status(&page, 200), "{page}");
    assert!(
        page.contains("invite only") && !page.contains("<script"),
        "{page}"
    );
    assert!(!page.contains("script-src"));

    let paired = open_journal(Admission::Open, Writing::Paired);
    let journal = id_to_hex(&paired.journal);
    let page = ask(&paired.site, &format!("GET /j/{journal}/signup")).await;
    assert!(has_status(&page, 404), "{page}");
    let head = ask(&paired.site, &format!("GET /j/{journal}")).await;
    assert!(!head.contains("/signup"));
}

#[tokio::test]
async fn a_signed_up_browser_renews_its_cert() {
    let open = open_journal(Admission::Open, Writing::Anyone);
    let me = browser(1);
    let (answer, made) = sign_up(&open, &me).await;
    let identity = answer_json(&answer)["identity"].clone();
    let ask = json!({
        "identity": identity,
        "device": to_hex(me.device.public_key().as_bytes()),
        "last": made["cert"]["id"],
    });
    let answer = post(&open, "renew", &ask).await;
    assert!(has_status(&answer, 200), "{answer}");
    let renewal = answer_json(&answer);
    assert_eq!(renewal["seq"], 2);
    assert_eq!(renewal["prev"], made["cert"]["id"]);
    let signed = json!({ "entry": sign(&me.root, &renewal) });
    for _ in 0..2 {
        let answer = post(&open, "renewed", &signed).await;
        assert!(has_status(&answer, 200), "{answer}");
    }
    // The log moved on, so the old end is out of step now.
    let answer = post(&open, "renew", &ask).await;
    assert!(has_status(&answer, 409), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "out_of_step");
    let answer = post(&open, "renewed", &json!({ "entry": "zz" })).await;
    assert!(has_status(&answer, 400), "{answer}");
}
