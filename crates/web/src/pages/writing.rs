//! Writing from a paired browser (SPEC §4.4): the write page, and the two
//! requests its script makes. The gateway seals each entry, the browser
//! signs it, and hands it back in.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use journal_core::Id;
use journal_daemon::DaemonError;
use journal_daemon::hex::{id_from_hex, id_to_hex, to_hex};
use journal_daemon::read::topics;
use journal_daemon::sign::now_ms;
use journal_daemon::web_write::{HandedIn, hand_in as take_entry, prepare as seal};
use serde::Serialize;

use super::entry::{entry_html, find_entry};
use super::{
    Site, UsesScript, missing, not_listed, page_without_ads, read_journal, trouble, use_journal,
};
use crate::asks::{HandIn, Prepare, read_hand_in, read_prepare};
use crate::hourly::{Busy, HourlyCap};
use crate::html::escape;
use crate::limits::Visitor;
use crate::settings::Writing;
use crate::shown::Shown;

/// The most a write request may carry: an entry and its body, in hex.
pub const MAX_WRITE_BYTES: usize = 192 * 1024;

#[derive(Serialize)]
struct PrepareAnswer {
    id: String,
    seq: u64,
    prev: Option<String>,
    entry: String,
    body: Option<String>,
}

#[derive(Serialize)]
struct HandInAnswer {
    held: bool,
}

#[derive(Serialize)]
struct Problem {
    /// For the script: "behind", "out_of_step", "not_paired", "busy",
    /// "refused", "missing", "bad", or "trouble".
    code: &'static str,
    why: String,
}

/// `POST /j/<journal>/prepare`: seal an entry for a browser's key.
pub async fn prepare(
    State(site): State<Arc<Site>>,
    ConnectInfo(Visitor(address)): ConnectInfo<Visitor>,
    Path(journal): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let journal = match writable(&site, &journal, &headers, &body) {
        Ok(journal) => journal,
        Err(answer) => return *answer,
    };
    let journal = &journal;
    if let Some(answer) = take_turn(&site.prepares, address) {
        return answer;
    }
    let Some(Prepare { key, last, write }) = read_prepare(&body) else {
        return bad();
    };
    let sealed = read_journal(&site, journal, move |local| {
        seal(local, &key, last, &write, now_ms())
    })
    .await;
    match sealed {
        Ok(prepared) => json(
            StatusCode::OK,
            &PrepareAnswer {
                id: id_to_hex(&prepared.id),
                seq: prepared.seq,
                prev: prepared.prev.as_ref().map(id_to_hex),
                entry: to_hex(&prepared.envelope),
                body: prepared.body.as_deref().map(to_hex),
            },
        ),
        Err(error) => problem_from(&error),
    }
}

/// `POST /j/<journal>/send`: take a signed entry back.
pub async fn hand_in(
    State(site): State<Arc<Site>>,
    ConnectInfo(Visitor(address)): ConnectInfo<Visitor>,
    Path(journal): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let journal = match writable(&site, &journal, &headers, &body) {
        Ok(journal) => journal,
        Err(answer) => return *answer,
    };
    let journal = &journal;
    if let Some(answer) = take_turn(&site.hand_ins, address) {
        return answer;
    }
    let Some(HandIn {
        entry: signed,
        body: words,
    }) = read_hand_in(&body)
    else {
        return bad();
    };
    let taken = use_journal(&site, journal, move |local| {
        take_entry(local, &signed, words, now_ms())
    })
    .await;
    match taken {
        Ok((id, went)) => {
            journal.announce(&[id]);
            let held = went == HandedIn::Held;
            json(StatusCode::OK, &HandInAnswer { held })
        }
        Err(error) => problem_from(&error),
    }
}

/// The journal, if this is a write request we take: writing is on, it
/// comes from our own pages, and it is JSON of a size we take.
pub(super) fn writable(
    site: &Site,
    journal: &str,
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<Arc<Shown>, Box<Response>> {
    if site.writing == Writing::Off {
        return Err(Box::new(missing(site)));
    }
    let journal = site
        .journal(journal)
        .ok_or_else(|| Box::new(missing(site)))?;
    let origin = headers.get(header::ORIGIN).map(|v| v.as_bytes());
    if site.public.is_empty() || origin != Some(site.public.as_bytes()) {
        let why = wrong_origin(&site.public, origin);
        return Err(Box::new(problem(StatusCode::FORBIDDEN, "bad", &why)));
    }
    let kind = headers.get(header::CONTENT_TYPE).map(|v| v.as_bytes());
    if !kind.is_some_and(|k| k.starts_with(b"application/json")) {
        return Err(Box::new(bad()));
    }
    if body.len() > MAX_WRITE_BYTES {
        return Err(Box::new(problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "bad",
            "that is too long",
        )));
    }
    Ok(journal)
}

/// Says both addresses, so an operator who set `public` wrong can see it.
fn wrong_origin(public: &str, origin: Option<&[u8]>) -> String {
    let came: String = origin
        .map(String::from_utf8_lossy)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    format!(
        "please write from this site's own pages: this site is set up as '{public}', \
         but this page is at '{came}'"
    )
}

/// A "too many" answer, if this address or the site used up its hour.
pub(super) fn take_turn(cap: &HourlyCap, address: SocketAddr) -> Option<Response> {
    let why = match cap.take(address.ip(), Instant::now()) {
        Ok(()) => return None,
        Err(Busy::FromYou) => "you have written a lot this hour; please wait a while",
        Err(Busy::Everyone) => "this site is busy; please try again later",
    };
    Some(problem(StatusCode::TOO_MANY_REQUESTS, "busy", why))
}

pub(super) fn problem_from(error: &DaemonError) -> Response {
    let (status, code) = match error {
        DaemonError::NotPaired => (StatusCode::FORBIDDEN, "not_paired"),
        DaemonError::SiteBehind => (StatusCode::CONFLICT, "behind"),
        DaemonError::OutOfStep => (StatusCode::CONFLICT, "out_of_step"),
        DaemonError::NoSuchPost | DaemonError::NoSuchTopic | DaemonError::NoSuchEntry => {
            (StatusCode::NOT_FOUND, "missing")
        }
        DaemonError::NotYourEntry | DaemonError::NothingToChange => {
            (StatusCode::UNPROCESSABLE_ENTITY, "refused")
        }
        DaemonError::Refused(_) | DaemonError::Entry(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "refused")
        }
        DaemonError::NotForWeb => (StatusCode::BAD_REQUEST, "bad"),
        DaemonError::NeedsInvite | DaemonError::AlreadyHere => {
            (StatusCode::UNPROCESSABLE_ENTITY, "refused")
        }
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "trouble"),
    };
    let why = match code {
        "trouble" => "something went wrong; please try again later".to_string(),
        _ => error.to_string(),
    };
    problem(status, code, &why)
}

pub(super) fn bad() -> Response {
    problem(
        StatusCode::BAD_REQUEST,
        "bad",
        "that request makes no sense",
    )
}

fn problem(status: StatusCode, code: &'static str, why: &str) -> Response {
    let why = why.to_string();
    json(status, &Problem { code, why })
}

pub(super) fn json(status: StatusCode, value: &impl Serialize) -> Response {
    match serde_json::to_string(value) {
        Ok(text) => (status, [(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// What the write page is for: a new post in a topic, or a comment.
#[derive(Clone, Copy)]
enum WriteWhat {
    Post { topic: Id },
    Comment { post: Id },
}

/// `GET /j/<journal>/write?topic=<id>` or `?post=<id>`, or for one post
/// or comment `?entry=<id>`, `?star=<post>`, or `?unstar=<post>`. The script fills it in.
/// No ads (SPEC §3).
pub async fn write_page(
    State(site): State<Arc<Site>>,
    Path(journal): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    if let Some((id, star)) = query.as_deref().and_then(read_entry) {
        return entry_page(&site, journal, id, star).await;
    }
    let Some(what) = query.as_deref().and_then(read_what) else {
        return missing(&site);
    };
    let found = read_journal(&site, journal, move |local| {
        let store = &local.store;
        match what {
            WriteWhat::Post { topic } => topics(store)?
                .into_iter()
                .find(|t| t.id == topic)
                .map(|t| t.title)
                .ok_or(DaemonError::NoSuchTopic),
            WriteWhat::Comment { post } => store
                .viewer()
                .post(&post)
                .map(|p| p.title)
                .ok_or(DaemonError::NoSuchPost),
        }
    })
    .await;
    let name = match found {
        Ok(name) => name,
        Err(DaemonError::NoSuchPost | DaemonError::NoSuchTopic) => return missing(&site),
        Err(_) => return trouble(&site),
    };
    let main = write_html(&site, journal, &what, &name);
    let title = match what {
        WriteWhat::Post { .. } => "New post",
        WriteWhat::Comment { .. } => "Comment",
    };
    let mut response = not_listed(page_without_ads(&site, title, &main));
    response.extensions_mut().insert(UsesScript);
    response
}

async fn entry_page(site: &Site, journal: &Shown, id: Id, star: Option<bool>) -> Response {
    let found = read_journal(site, journal, move |local| find_entry(&local.store, &id)).await;
    let entry = match found {
        Ok(entry) => entry,
        Err(DaemonError::NoSuchEntry | DaemonError::NoSuchPost) => return missing(site),
        Err(_) => return trouble(site),
    };
    if star.is_some() && entry.id != entry.post {
        return missing(site);
    }
    let main = entry_html(site, journal, &entry, star);
    let title = match entry.id == entry.post {
        true => "Post",
        false => "Comment",
    };
    let mut response = not_listed(page_without_ads(site, title, &main));
    response.extensions_mut().insert(UsesScript);
    response
}

/// `entry=<id>`, `star=<post>`, or `unstar=<post>`: the ID, and whether
/// to star or unstar it.
fn read_entry(query: &str) -> Option<(Id, Option<bool>)> {
    let (name, value) = query.split_once('=')?;
    let star = match name {
        "entry" => None,
        "star" => Some(true),
        "unstar" => Some(false),
        _ => return None,
    };
    Some((id_from_hex(value)?, star))
}

fn read_what(query: &str) -> Option<WriteWhat> {
    let (name, value) = query.split_once('=')?;
    let id = id_from_hex(value)?;
    match name {
        "topic" => Some(WriteWhat::Post { topic: id }),
        "post" => Some(WriteWhat::Comment { post: id }),
        _ => None,
    }
}

fn write_html(site: &Site, journal: &Shown, what: &WriteWhat, name: &str) -> String {
    let base = &site.path;
    let id = id_to_hex(&journal.id);
    let (heading, back, data, title_box) = match what {
        WriteWhat::Post { topic } => (
            "New post in",
            format!("{base}/j/{id}/t/{}", id_to_hex(topic)),
            format!("data-topic=\"{}\"", id_to_hex(topic)),
            "<p><label>Title<br><input id=\"write-title\" maxlength=\"200\" required></label></p>\n",
        ),
        WriteWhat::Comment { post } => (
            "Comment on",
            format!("{base}/j/{id}/p/{}", id_to_hex(post)),
            format!("data-post=\"{}\"", id_to_hex(post)),
            "",
        ),
    };
    format!(
        "<h1 dir=\"auto\">{heading} <a href=\"{back}\">{name}</a></h1>\n\
         <noscript><p>Writing needs JavaScript. Reading works without it.</p></noscript>\n\
         <p id=\"write-problem\" class=\"problem\" hidden></p>\n\
         <p id=\"write-unpaired\" hidden><span id=\"write-unpaired-why\"></span> \
         <a href=\"{base}/j/{id}/pair\">Pair this browser</a></p>\n\
         <form id=\"write\" data-journal=\"{id}\" data-base=\"{base}\" data-back=\"{back}\" {data} hidden>\n\
         <p id=\"write-who\" class=\"quiet\"></p>\n\
         {title_box}\
         <p><label>Words<br><textarea id=\"write-text\" rows=\"10\" required></textarea></label></p>\n\
         <p><button id=\"write-send\">Send</button> <span id=\"write-state\" aria-live=\"polite\"></span></p>\n\
         </form>\n\
         <script type=\"module\" src=\"{base}/web.js\"></script>",
        name = escape(name),
    )
}
