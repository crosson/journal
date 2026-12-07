//! What the pair page's script asks: a key's sigil and name, and whether
//! someone's app has said yes to it yet (SPEC §4.4). Read-only, and only
//! about public data.

use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use journal_core::display::{SIGIL_TILE, proquint_name, sigil};
use journal_core::identity::{Action, IdentityState, LogStatus};
use journal_core::{Id, PublicKey};
use journal_daemon::hex::{from_hex, id_from_hex, id_to_hex};
use journal_daemon::pair_code::key_id;
use journal_daemon::read::name_of;
use journal_daemon::sign::now_ms;
use journal_sync::session::Local;
use serde::Serialize;

use journal_core::limits::MAX_LABEL_CHARS;

use super::{Site, UsesScript, missing, not_listed, page_without_ads, read_journal, trouble};
use crate::html::escape;
use crate::names::Names;
use crate::settings::Writing;

/// A sigil as the script draws it: two SVG paths' colors and the cells.
#[derive(Debug, Serialize)]
pub struct SigilDrawing {
    pub tile: &'static str,
    pub fill: &'static str,
    /// SVG path data for the filled cells, on a 5×5 grid.
    pub cells: String,
}

#[derive(Debug, Serialize)]
pub struct Person {
    pub id: String,
    /// Like "~lusab-dorif".
    pub name: String,
    /// The name they claim, if any.
    pub display: Option<String>,
    pub sigil: SigilDrawing,
}

#[derive(Debug, Serialize)]
pub struct KeyCheck {
    /// The key's own name and picture, to match against the app.
    pub key_name: String,
    pub key_sigil: SigilDrawing,
    /// "waiting", "paired", "ran_out", or "turned_off".
    pub state: &'static str,
    /// Who the key posts as, once paired.
    pub person: Option<Person>,
    /// When its cert runs out, in ms.
    pub expires: Option<u64>,
    /// Whether that person starred the post asked about, if one was.
    pub starred: Option<bool>,
}

/// `GET /j/<journal>/key/<key in hex>`, only while writing is on.
/// `?post=<id>` also asks whether the key's person starred that post.
pub async fn key_check(
    State(site): State<Arc<Site>>,
    Path((journal, key)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    let Some(key) = read_key(&key) else {
        return missing(&site);
    };
    let post = match query.as_deref().map(|q| q.strip_prefix("post=")) {
        None => None,
        Some(Some(hex)) => match id_from_hex(hex) {
            Some(post) => Some(post),
            None => return missing(&site),
        },
        Some(None) => return missing(&site),
    };
    let names = journal.names.clone();
    let id = journal.id;
    let found = read_journal(&site, journal, move |local| {
        let mut check = check_key(local, &names.get(local), &id, &key, now_ms());
        if let Some(post) = post {
            check.starred = starred(local, &check, &post);
        }
        Ok(check)
    })
    .await;
    match found
        .ok()
        .and_then(|check| serde_json::to_string(&check).ok())
    {
        Some(text) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        None => trouble(&site),
    }
}

/// Whether the key's person starred `post`. None if it isn't paired.
pub fn starred(local: &Local, check: &KeyCheck, post: &Id) -> Option<bool> {
    let person = check.person.as_ref()?;
    let id = id_from_hex(&person.id)?;
    Some(local.store.viewer().starred(post, &id))
}

/// Lowercase hex of a real Ed25519 key, or nothing.
pub(super) fn read_key(text: &str) -> Option<PublicKey> {
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    PublicKey::from_bytes(&from_hex(text)?).ok()
}

pub fn check_key(
    local: &Local,
    names: &Names,
    journal: &Id,
    key: &PublicKey,
    now: u64,
) -> KeyCheck {
    let mut best: Option<(u8, Id, Option<u64>)> = None;
    for (identity, state) in &local.identities {
        let Some((rank, expires)) = standing(state, journal, key, now) else {
            continue;
        };
        if best.is_none_or(|(old, _, _)| rank > old) {
            best = Some((rank, *identity, expires));
        }
    }
    let key_id = key_id(key);
    let (state, person, expires) = match best {
        None => ("waiting", None, None),
        Some((rank, identity, expires)) => {
            (state_name(rank), Some(person(&identity, names)), expires)
        }
    };
    KeyCheck {
        key_name: proquint_name(&key_id),
        key_sigil: drawing(&key_id),
        state,
        person,
        expires,
        starred: None,
    }
}

const TURNED_OFF: u8 = 1;
const RAN_OUT: u8 = 2;
const PAIRED: u8 = 3;

fn state_name(rank: u8) -> &'static str {
    match rank {
        PAIRED => "paired",
        RAN_OUT => "ran_out",
        _ => "turned_off",
    }
}

/// How this key stands in one identity's log, if it has a cert here.
fn standing(
    state: &IdentityState,
    journal: &Id,
    key: &PublicKey,
    now: u64,
) -> Option<(u8, Option<u64>)> {
    let certs: Vec<_> = state
        .certs
        .iter()
        .filter(|r| r.cert.device_pub == *key && r.cert.covers(journal, Action::Post))
        .collect();
    if certs.is_empty() {
        return None;
    }
    let retired = matches!(state.status, LogStatus::Retired { .. });
    let expires = certs
        .iter()
        .filter(|r| r.revoked.is_none())
        .map(|r| r.cert.expires)
        .max();
    match expires {
        _ if retired => Some((TURNED_OFF, None)),
        None => Some((TURNED_OFF, None)),
        Some(when) if when > now => Some((PAIRED, Some(when))),
        Some(when) => Some((RAN_OUT, Some(when))),
    }
}

fn person(id: &Id, names: &Names) -> Person {
    Person {
        id: id_to_hex(id),
        name: name_of(id),
        display: names.get(id).cloned(),
        sigil: drawing(id),
    }
}

fn drawing(id: &Id) -> SigilDrawing {
    let sigil = sigil(id);
    let mut cells = String::new();
    for (y, row) in sigil.cells.iter().enumerate() {
        for (x, filled) in row.iter().enumerate() {
            if *filled {
                cells.push_str(&format!("M{x} {y}h1v1h-1z"));
            }
        }
    }
    SigilDrawing {
        tile: SIGIL_TILE,
        fill: sigil.color_hex(),
        cells,
    }
}

/// `GET /j/<journal>/pair`: the script fills it in. No ads (SPEC §3).
pub async fn pair_page(State(site): State<Arc<Site>>, Path(journal): Path<String>) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    let id = id_to_hex(&journal.id);
    let main = format!(
        "<h1 dir=\"auto\">Post from this browser</h1>\n\
         <p dir=\"auto\">In <a href=\"{base}/j/{id}\">{name}</a>. You need the Journal app, with this journal in it.</p>\n\
         <noscript><p>Pairing needs JavaScript. Reading works without it.</p></noscript>\n\
         <p id=\"pair-problem\" class=\"problem\" hidden></p>\n\
         <div id=\"pair\" data-journal=\"{id}\" data-base=\"{base}\" data-site=\"{site_name}\" hidden>\n\
         <p class=\"pair-key\">{svg}<strong id=\"pair-key-name\"></strong></p>\n\
         <p id=\"pair-state\" aria-live=\"polite\"></p>\n\
         <div id=\"pair-code-part\" hidden>\n\
         <p>In the app, open your page, find <b>Pair a browser</b>, and paste this code:</p>\n\
         <p><input id=\"pair-code\" readonly aria-label=\"Pair code\"> <button id=\"pair-copy\" type=\"button\">Copy</button></p>\n\
         <p class=\"quiet\">Check that the app shows the same picture and name. Saying yes there lets this browser post as you in this journal for 30 days.</p>\n\
         </div>\n\
         <p><button id=\"pair-again\" type=\"button\" hidden>Start over with a new key</button></p>\n\
         </div>\n\
         <script type=\"module\" src=\"{base}/web.js\"></script>",
        base = site.path,
        name = escape(&journal.name),
        site_name = escape(&code_site_name(&site.name)),
        svg = EMPTY_SIGIL,
    );
    let mut response = not_listed(page_without_ads(&site, "Post from this browser", &main));
    response.extensions_mut().insert(UsesScript);
    response
}

/// `GET /web.js`, only while writing is on.
pub async fn script(State(site): State<Arc<Site>>) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let kind = [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")];
    (kind, SCRIPT).into_response()
}

const SCRIPT: &str = include_str!("../web.js");

/// The script draws into these two paths.
pub(super) const EMPTY_SIGIL: &str = "<svg id=\"pair-sigil\" class=\"sigil big\" viewBox=\"0 0 5 5\" aria-hidden=\"true\">\
                           <path d=\"M0 0h5v5h-5z\"/><path/></svg> ";

/// The site's name as a pair code may carry it (SPEC §4.4).
fn code_site_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LABEL_CHARS)
        .collect();
    match plain.trim() {
        "" => "a website".to_string(),
        trimmed => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_name_fits_a_pair_code() {
        assert_eq!(code_site_name("RC Forums"), "RC Forums");
        assert_eq!(code_site_name(&"é".repeat(70)).chars().count(), 64);
        assert_eq!(code_site_name("a\nb\tc"), "abc");
        assert_eq!(code_site_name("  "), "a website");
    }
}
