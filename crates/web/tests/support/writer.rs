//! A journal with a paired browser, and requests as the browser's
//! script makes them. Rust signs here, as the script does.

use std::sync::Arc;

use journal_core::journal::PostRights;
use journal_core::{Id, SecretKey, Seed};
use journal_daemon::hex::{id_from_hex, id_to_hex, to_hex};
use journal_daemon::sign::now_ms;
use journal_daemon::{content, journals, pairing, topics};
use journal_web::ads::Ads;
use journal_web::limits::Limits;
use journal_web::look::Look;
use journal_web::pages::{MAX_WRITE_BYTES, Site};
use journal_web::settings::Writing;
use serde_json::{Value, json};

use super::{body, home, new_journal, send, shown};

pub const ORIGIN: &str = "https://forum.test";

pub struct Setup {
    pub _dir: tempfile::TempDir,
    pub home: journal_daemon::Home,
    pub journal: Id,
    pub topic: Id,
    pub post: Id,
}

/// A journal with a topic and a post, and a browser paired with it.
pub fn setup() -> Setup {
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

pub fn browser() -> SecretKey {
    SecretKey::from_bytes(&[1; 32])
}

pub fn new_site(setup: &Setup, change: impl FnOnce(&mut Site)) -> Arc<Site> {
    let open = journals::open(&setup.home, "RC").unwrap();
    let journals = vec![shown(&setup.home, "RC", open)];
    let mut site = Site::new("Forum", "", journals, Look::default(), Ads::default());
    site.writing = Writing::Paired;
    site.public = ORIGIN.to_string();
    change(&mut site);
    Arc::new(site)
}

pub fn writing_site(setup: &Setup) -> Arc<Site> {
    new_site(setup, |_| {})
}

pub fn big_limits() -> Limits {
    Limits {
        request_bytes: MAX_WRITE_BYTES * 2,
        ..Limits::default()
    }
}

/// POST JSON as the site's own page would.
pub async fn post_json(site: &Arc<Site>, setup: &Setup, what: &str, body: &Value) -> String {
    let path = format!("POST /j/{}/{what}", id_to_hex(&setup.journal));
    let headers = [("Origin", ORIGIN), ("Content-Type", "application/json")];
    send(site, &path, &headers, &body.to_string(), big_limits()).await
}

pub fn answer_json(answer: &str) -> Value {
    serde_json::from_str(body(answer)).unwrap()
}

pub fn new_post(setup: &Setup, last: Option<&str>, title: &str) -> Value {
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
pub fn signed(prepared: &Value) -> Value {
    let id = id_from_hex(prepared["id"].as_str().unwrap()).unwrap();
    let signature = browser().sign_entry_id(&id);
    let entry = format!(
        "{}{}",
        prepared["entry"].as_str().unwrap(),
        to_hex(signature.as_bytes())
    );
    json!({ "entry": entry, "body": prepared["body"] })
}
