//! What the pair page's script asks: a key's sigil and name, and whether
//! someone's app has said yes to it yet (SPEC §4.4). Read-only, and only
//! about public data.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use journal_core::display::{SIGIL_TILE, proquint_name, sigil};
use journal_core::identity::{Action, IdentityState, LogStatus};
use journal_core::{Id, PublicKey};
use journal_daemon::hex::{from_hex, id_to_hex};
use journal_daemon::pair_code::key_id;
use journal_daemon::read::name_of;
use journal_daemon::sign::now_ms;
use journal_sync::session::Local;
use serde::Serialize;

use super::{Site, missing, read_journal, trouble};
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
}

/// `GET /j/<journal>/key/<key in hex>`, only while writing is on.
pub async fn key_check(
    State(site): State<Arc<Site>>,
    Path((journal, key)): Path<(String, String)>,
) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let Some(key) = read_key(&key) else {
        return missing(&site);
    };
    let names = journal.names.clone();
    let id = journal.id;
    let found = read_journal(&site, journal, move |local| {
        Ok(check_key(local, &names.get(local), &id, &key, now_ms()))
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

/// Lowercase hex of a real Ed25519 key, or nothing.
fn read_key(text: &str) -> Option<PublicKey> {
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
