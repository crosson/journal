// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Writing from a paired browser (SPEC §4.4): the write page, preparing
//! an entry, and handing it in signed. Rust signs here, as the browser's
//! script does.

mod support;

use std::sync::Arc;

use journal_core::journal::PostRights;
use journal_core::{Id, SecretKey, Seed};
use journal_daemon::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use journal_daemon::sign::now_ms;
use journal_daemon::{content, journals, pairing, topics};
use journal_web::ads::Ads;
use journal_web::hourly::HourlyCap;
use journal_web::limits::Limits;
use journal_web::look::Look;
use journal_web::pages::{MAX_WRITE_BYTES, Site};
use journal_web::settings::Writing;
use serde_json::{Value, json};
use support::*;

const ORIGIN: &str = "https://forum.test";

struct Setup {
    _dir: tempfile::TempDir,
    home: journal_daemon::Home,
    journal: Id,
    topic: Id,
    post: Id,
}

/// A journal with a topic and a post, and a browser paired with it.
fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let mut open = new_journal(&home, "RC", "Planes");
    let rights = PostRights::Members;
    let topic = topics::create_topic(&mut open.writer(), "Talk", "", rights).unwrap();
    let post = content::post(&mut open.writer(), &topic, "Hello", "words", &[]).unwrap();
    let journal = open.store.id();
    drop(open);
    let code = format!(
        "jrnl-pair:{}?key={}&site=x",
        id_to_hex(&journal),
        to_hex(browser().public_key().as_bytes())
    );
    pairing::pair(&home, &Seed::from_bytes([7; 32]), &code, now_ms()).unwrap();
    Setup {
        _dir: dir,
        home,
        journal,
        topic,
        post,
    }
}

fn browser() -> SecretKey {
    SecretKey::from_bytes(&[1; 32])
}

fn new_site(setup: &Setup, change: impl FnOnce(&mut Site)) -> Arc<Site> {
    let open = journals::open(&setup.home, "RC").unwrap();
    let journals = vec![shown(&setup.home, "RC", open)];
    let mut site = Site::new("Forum", "", journals, Look::default(), Ads::default());
    site.writing = Writing::Paired;
    site.public = ORIGIN.to_string();
    change(&mut site);
    Arc::new(site)
}

fn writing_site(setup: &Setup) -> Arc<Site> {
    new_site(setup, |_| {})
}

fn big_limits() -> Limits {
    Limits {
        request_bytes: MAX_WRITE_BYTES * 2,
        ..Limits::default()
    }
}

/// POST JSON as the site's own page would.
async fn post_json(site: &Arc<Site>, setup: &Setup, what: &str, body: &Value) -> String {
    let path = format!("POST /j/{}/{what}", id_to_hex(&setup.journal));
    let headers = [("Origin", ORIGIN), ("Content-Type", "application/json")];
    send(site, &path, &headers, &body.to_string(), big_limits()).await
}

fn answer_json(answer: &str) -> Value {
    serde_json::from_str(body(answer)).unwrap()
}

fn new_post(setup: &Setup, last: Option<&str>, title: &str) -> Value {
    json!({
        "key": to_hex(browser().public_key().as_bytes()),
        "last": last,
        "topic": id_to_hex(&setup.topic),
        "title": title,
        "text": "From a browser",
    })
}

/// What the script does with a prepared entry: sign its ID, and put the
/// signature after the entry.
fn signed(prepared: &Value) -> Value {
    let id = id_from_hex(prepared["id"].as_str().unwrap()).unwrap();
    let signature = browser().sign_entry_id(&id);
    let entry = format!(
        "{}{}",
        prepared["entry"].as_str().unwrap(),
        to_hex(signature.as_bytes())
    );
    json!({ "entry": entry, "body": prepared["body"] })
}

#[tokio::test]
async fn a_paired_browser_posts_and_comments_through_the_site() {
    let setup = setup();
    let site = writing_site(&setup);
    let answer = post_json(
        &site,
        &setup,
        "prepare",
        &new_post(&setup, None, "From the web"),
    )
    .await;
    assert!(has_status(&answer, 200), "{answer}");
    let prepared = answer_json(&answer);
    assert_eq!(prepared["seq"], 0);
    assert!(prepared["prev"].is_null());
    let entry = from_hex(prepared["entry"].as_str().unwrap()).unwrap();
    assert_eq!(prepared["id"], id_to_hex(&Id::hash_of(&entry)));

    let answer = post_json(&site, &setup, "send", &signed(&prepared)).await;
    assert!(has_status(&answer, 200), "{answer}");
    assert_eq!(answer_json(&answer)["held"], false);
    let id = prepared["id"].as_str().unwrap();
    let page = ask(
        &site,
        &format!("GET /j/{}/p/{id}", id_to_hex(&setup.journal)),
    )
    .await;
    assert!(page.contains("From the web"), "{page}");

    let comment = json!({
        "key": to_hex(browser().public_key().as_bytes()),
        "last": id,
        "post": id_to_hex(&setup.post),
        "text": "A comment from the web",
    });
    let answer = post_json(&site, &setup, "prepare", &comment).await;
    let prepared = answer_json(&answer);
    assert_eq!(
        (prepared["seq"].as_u64(), prepared["prev"].as_str()),
        (Some(1), Some(id))
    );
    let answer = post_json(&site, &setup, "send", &signed(&prepared)).await;
    assert!(has_status(&answer, 200), "{answer}");
    let path = format!(
        "GET /j/{}/p/{}",
        id_to_hex(&setup.journal),
        id_to_hex(&setup.post)
    );
    assert!(ask(&site, &path).await.contains("A comment from the web"));
}

#[tokio::test]
async fn the_browser_must_say_where_it_left_off() {
    let setup = setup();
    let site = writing_site(&setup);
    let unknown = id_to_hex(&Id::hash_of(b"never seen here"));
    let answer = post_json(
        &site,
        &setup,
        "prepare",
        &new_post(&setup, Some(&unknown), "x"),
    )
    .await;
    assert!(has_status(&answer, 409), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "behind");

    let first =
        answer_json(&post_json(&site, &setup, "prepare", &new_post(&setup, None, "x")).await);
    post_json(&site, &setup, "send", &signed(&first)).await;
    let answer = post_json(&site, &setup, "prepare", &new_post(&setup, None, "again")).await;
    assert!(has_status(&answer, 409), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "out_of_step");
}

#[tokio::test]
async fn only_json_from_our_own_pages_is_taken() {
    let setup = setup();
    let site = writing_site(&setup);
    let path = format!("POST /j/{}/prepare", id_to_hex(&setup.journal));
    let words = new_post(&setup, None, "x").to_string();
    let json_kind = ("Content-Type", "application/json");
    for headers in [
        vec![json_kind],
        vec![("Origin", "https://evil.test"), json_kind],
        vec![("Origin", "https://forum.test.evil.test"), json_kind],
        vec![("Origin", "null"), json_kind],
    ] {
        let answer = send(&site, &path, &headers, &words, big_limits()).await;
        assert!(has_status(&answer, 403), "{headers:?}: {answer}");
    }
    let plain = [("Origin", ORIGIN), ("Content-Type", "text/plain")];
    let answer = send(&site, &path, &plain, &words, big_limits()).await;
    assert!(has_status(&answer, 400), "{answer}");

    for nonsense in [
        json!({"key": "zz", "last": null, "topic": id_to_hex(&setup.topic), "title": "x", "text": "y"}),
        json!({"key": to_hex(browser().public_key().as_bytes()), "last": null, "text": "no topic or post"}),
        json!({"key": to_hex(browser().public_key().as_bytes()), "last": null, "post": id_to_hex(&setup.post), "title": "comments have no title", "text": "y"}),
        json!({"key": to_hex(browser().public_key().as_bytes()), "last": null, "topic": id_to_hex(&setup.topic), "title": "x", "text": "y", "extra": 1}),
    ] {
        let answer = post_json(&site, &setup, "prepare", &nonsense).await;
        assert!(has_status(&answer, 400), "{nonsense}: {answer}");
    }
    let answer = post_json(
        &site,
        &setup,
        "send",
        &json!({"entry": "not hex", "body": null}),
    )
    .await;
    assert!(has_status(&answer, 400), "{answer}");
    let answer = post_json(
        &site,
        &setup,
        "send",
        &json!({"entry": "00ff", "body": null}),
    )
    .await;
    assert!(has_status(&answer, 422), "{answer}");
}

#[tokio::test]
async fn a_stranger_key_gets_nothing_prepared() {
    let setup = setup();
    let site = writing_site(&setup);
    let mut asked = new_post(&setup, None, "x");
    asked["key"] = json!(to_hex(
        SecretKey::from_bytes(&[2; 32]).public_key().as_bytes()
    ));
    let answer = post_json(&site, &setup, "prepare", &asked).await;
    assert!(has_status(&answer, 403), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "not_paired");
}

#[tokio::test]
async fn requests_too_big_are_refused() {
    let setup = setup();
    let site = writing_site(&setup);
    let mut asked = new_post(&setup, None, "x");
    asked["text"] = json!("w".repeat(MAX_WRITE_BYTES));
    let answer = post_json(&site, &setup, "prepare", &asked).await;
    assert!(has_status(&answer, 413), "{answer}");
    // Words too long for a post are refused before anything is signed.
    asked["text"] = json!("w".repeat(70 * 1024));
    let answer = post_json(&site, &setup, "prepare", &asked).await;
    assert!(has_status(&answer, 422), "{answer}");
}

#[tokio::test]
async fn there_are_caps_each_hour() {
    let setup = setup();
    let site = new_site(&setup, |site| {
        site.prepares = HourlyCap::new(100, 2);
        site.hand_ins = HourlyCap::new(100, 1);
    });
    let first =
        answer_json(&post_json(&site, &setup, "prepare", &new_post(&setup, None, "x")).await);
    let id = first["id"].as_str().unwrap().to_string();
    assert!(has_status(
        &post_json(&site, &setup, "send", &signed(&first)).await,
        200
    ));
    let second = post_json(&site, &setup, "prepare", &new_post(&setup, Some(&id), "y")).await;
    assert!(has_status(&second, 200), "{second}");
    let answer = post_json(&site, &setup, "send", &signed(&answer_json(&second))).await;
    assert!(has_status(&answer, 429), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "busy");
    let answer = post_json(&site, &setup, "prepare", &new_post(&setup, Some(&id), "z")).await;
    assert!(has_status(&answer, 429), "{answer}");
}

#[tokio::test]
async fn with_writing_off_nothing_is_taken() {
    let setup = setup();
    let site = new_site(&setup, |site| site.writing = Writing::Off);
    let answer = post_json(&site, &setup, "prepare", &new_post(&setup, None, "x")).await;
    assert!(has_status(&answer, 404), "{answer}");
    let path = format!(
        "GET /j/{}/write?topic={}",
        id_to_hex(&setup.journal),
        id_to_hex(&setup.topic)
    );
    assert!(has_status(&ask(&site, &path).await, 404));
    let topic = ask(
        &site,
        &format!(
            "GET /j/{}/t/{}",
            id_to_hex(&setup.journal),
            id_to_hex(&setup.topic)
        ),
    )
    .await;
    assert!(!topic.contains("/write?"));
    let post = ask(
        &site,
        &format!(
            "GET /j/{}/p/{}",
            id_to_hex(&setup.journal),
            id_to_hex(&setup.post)
        ),
    )
    .await;
    assert!(!post.contains("/write?"));
}

#[tokio::test]
async fn the_write_page_runs_our_script_and_has_no_ads() {
    let setup = setup();
    let site = new_site(&setup, |site| {
        site.ads = Ads {
            top: "<p>top ad</p>".into(),
            side: String::new(),
            bottom: String::new(),
        };
    });
    let journal = id_to_hex(&setup.journal);
    let topic = id_to_hex(&setup.topic);
    let post = id_to_hex(&setup.post);

    let page = ask(&site, &format!("GET /j/{journal}/t/{topic}")).await;
    assert!(
        page.contains(&format!("href=\"/j/{journal}/write?topic={topic}\"")),
        "{page}"
    );
    assert!(!page.contains("<script"));
    let page = ask(&site, &format!("GET /j/{journal}/p/{post}")).await;
    assert!(page.contains(&format!("href=\"/j/{journal}/write?post={post}\"")));

    let page = ask(&site, &format!("GET /j/{journal}/write?topic={topic}")).await;
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("script-src 'self'"));
    assert!(!page.contains("<iframe"), "no ads where you write");
    assert!(page.to_lowercase().contains("x-robots-tag: noindex"));
    assert!(page.contains(&format!("data-topic=\"{topic}\"")));
    assert!(page.contains("id=\"write-title\""));

    let page = ask(&site, &format!("GET /j/{journal}/write?post={post}")).await;
    assert!(page.contains(&format!("data-post=\"{post}\"")));
    assert!(!page.contains("id=\"write-title\""));
    assert!(page.contains("Hello"));

    for odd in [
        format!("topic={post}"),
        format!("post={topic}"),
        "topic=zz".to_string(),
        format!("other={topic}"),
        String::new(),
    ] {
        let page = ask(&site, &format!("GET /j/{journal}/write?{odd}")).await;
        assert!(has_status(&page, 404), "{odd}");
    }
}

#[tokio::test]
async fn a_wrong_origin_is_named_so_the_operator_can_fix_it() {
    let setup = setup();
    let site = writing_site(&setup);
    let path = format!("POST /j/{}/prepare", id_to_hex(&setup.journal));
    let headers = [
        ("Origin", "http://127.0.0.1:8080"),
        ("Content-Type", "application/json"),
    ];
    let words = new_post(&setup, None, "x").to_string();
    let answer = send(&site, &path, &headers, &words, big_limits()).await;
    let why = answer_json(&answer)["why"].as_str().unwrap().to_string();
    assert!(
        why.contains(ORIGIN) && why.contains("http://127.0.0.1:8080"),
        "{why}"
    );
}
