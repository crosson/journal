//! A site over real HTTP, and journals to put in it.

// Each test file uses only some of these.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use journal_core::Seed;
use journal_core::journal::Knobs;
use journal_daemon::info::description_of;
use journal_daemon::journals::{OpenJournal, create_with, share};
use journal_daemon::{Home, known_peers};
use journal_web::ads::Ads;
use journal_web::limits::Limits;
use journal_web::look::Look;
use journal_web::names::NameCache;
use journal_web::pages::{Site, serve};
use journal_web::settings::Writing;
use journal_web::shown::Shown;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub mod writer;

pub fn site(path: &str, journals: Vec<Shown>) -> Arc<Site> {
    site_with(path, journals, Look::default())
}

pub fn site_with(path: &str, journals: Vec<Shown>, look: Look) -> Arc<Site> {
    let ads = Ads::default();
    Arc::new(Site::new("My <Site>", path, journals, look, ads))
}

pub fn site_with_ads(path: &str, journals: Vec<Shown>, ads: Ads) -> Arc<Site> {
    let look = Look::default();
    Arc::new(Site::new("My <Site>", path, journals, look, ads))
}

/// A site with writing on, as `writing = paired` gives.
pub fn site_writing(journals: Vec<Shown>) -> Arc<Site> {
    let mut site = Site::new("My <Site>", "", journals, Look::default(), Ads::default());
    site.writing = Writing::Paired;
    Arc::new(site)
}

/// The body of an answer: what comes after the headers.
pub fn body(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

pub fn home(dir: &Path) -> Home {
    let home = Home::at(dir.to_path_buf());
    home.make_folders().unwrap();
    home
}

/// A new public journal, open for its founder.
pub fn new_journal(home: &Home, name: &str, description: &str) -> OpenJournal {
    let seed = Seed::from_bytes([7; 32]);
    create_with(home, &seed, name, description, Knobs::defaults(), None).unwrap()
}

/// The journal as the site shows it.
pub fn shown(home: &Home, name: &str, open: OpenJournal) -> Shown {
    let id = open.store.id();
    let description = description_of(&open.store).unwrap();
    let peers = known_peers::load(home, &id).unwrap();
    Shown {
        id,
        name: name.to_string(),
        description,
        local: share(home, open, peers).unwrap(),
        names: NameCache::default(),
        sync_soon: None,
        announcer: None,
    }
}

/// The whole answer, headers and all. `request` is like "GET /".
pub async fn ask(site: &Arc<Site>, request: &str) -> String {
    send(site, request, &[], "", Limits::default()).await
}

/// Like `ask`, with these headers and this body.
pub async fn send(
    site: &Arc<Site>,
    request: &str,
    headers: &[(&str, &str)],
    body: &str,
    limits: Limits,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(serve(listener, site.clone(), limits));
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mut text = format!("{request} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n");
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    text.push_str(body);
    // A site may answer before reading all of a request it won't take.
    let _ = stream.write_all(text.as_bytes()).await;
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer).await;
    serving.abort();
    answer
}

pub fn has_status(answer: &str, status: u16) -> bool {
    answer.starts_with(&format!("HTTP/1.1 {status}"))
}

/// Times are in milliseconds; make the next one later, so order is sure.
pub fn tick() {
    std::thread::sleep(std::time::Duration::from_millis(2));
}
