//! A signed-up browser renews its 30-day cert (SPEC §4.4): the site seals
//! the same cert with a new end, and the browser's root key signs it.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use journal_daemon::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use journal_daemon::sign::now_ms;
use journal_daemon::web_renew;
use serde::{Deserialize, Serialize};

use super::pairing::read_key;
use super::writing::{bad, json, problem_from, take_turn, writable};
use super::{Site, read_journal, refresh_identities, use_journal};
use crate::limits::Visitor;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewAsk {
    identity: String,
    device: String,
    /// The end of the identity's log, as the browser knows it.
    last: String,
}

#[derive(Serialize)]
struct RenewAnswer {
    id: String,
    seq: u64,
    prev: Option<String>,
    entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenewedAsk {
    /// The entry, then its signature.
    entry: String,
}

/// `POST /j/<journal>/renew`: seal a renewed cert.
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
    let Ok(asked) = serde_json::from_slice::<RenewAsk>(&body) else {
        return bad();
    };
    let (Some(identity), Some(device), Some(last)) = (
        id_from_hex(&asked.identity),
        read_key(&asked.device),
        id_from_hex(&asked.last),
    ) else {
        return bad();
    };
    let sealed = read_journal(&site, journal, move |local| {
        web_renew::prepare(local, &identity, &device, last, now_ms())
    })
    .await;
    match sealed {
        Ok(made) => json(
            StatusCode::OK,
            &RenewAnswer {
                id: id_to_hex(&made.id),
                seq: made.seq,
                prev: made.prev.as_ref().map(id_to_hex),
                entry: to_hex(&made.envelope),
            },
        ),
        Err(error) => problem_from(&error),
    }
}

/// `POST /j/<journal>/renewed`: take the signed cert.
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
    let Some(signed) = serde_json::from_slice::<RenewedAsk>(&body)
        .ok()
        .and_then(|asked| from_hex(&asked.entry))
    else {
        return bad();
    };
    let taken = use_journal(&site, journal, move |local| {
        web_renew::hand_in(local, &signed, now_ms())
    })
    .await;
    match taken {
        Ok(()) => {
            refresh_identities(&site).await;
            if let Some(sync) = &journal.sync_soon {
                sync.ask();
            }
            json(StatusCode::OK, &serde_json::json!({}))
        }
        Err(error) => problem_from(&error),
    }
}
