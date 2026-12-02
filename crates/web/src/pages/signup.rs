//! Signing up from the web (SPEC §4.4), only with `writing = anyone`: the
//! gateway seals a new identity, its web cert, and its join; the browser
//! signs them and hands all three back.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use journal_daemon::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use journal_daemon::sign::now_ms;
use journal_daemon::web_signup::{self, SignupKeys, SignupSigned};
use journal_daemon::web_write::{HandedIn, Prepared};
use serde::{Deserialize, Serialize};

use super::pairing::read_key;
use super::writing::{bad, json, problem_from, take_turn, writable};
use super::{Site, missing, read_journal, use_journal};
use crate::settings::Writing;

/// Sign-ups each address, and everyone, may make each hour.
pub const SIGNUPS_EACH: u32 = 5;
pub const SIGNUPS_ALL: u32 = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignupAsk {
    root: String,
    next_root_hash: String,
    device: String,
}

#[derive(Serialize)]
struct ToSign {
    id: String,
    seq: u64,
    prev: Option<String>,
    entry: String,
}

#[derive(Serialize)]
struct SignupAnswer {
    inception: ToSign,
    cert: ToSign,
    admit: ToSign,
}

/// Each entry, then its signature.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JoinAsk {
    inception: String,
    cert: String,
    admit: String,
}

#[derive(Serialize)]
struct JoinAnswer {
    identity: String,
    held: bool,
}

/// `POST /j/<journal>/signup`: seal the three entries for these keys.
pub async fn prepare(
    State(site): State<Arc<Site>>,
    ConnectInfo(visitor): ConnectInfo<crate::limits::Visitor>,
    Path(journal): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if site.writing != Writing::Anyone {
        return missing(&site);
    }
    let journal = match writable(&site, &journal, &headers, &body) {
        Ok(journal) => journal,
        Err(answer) => return *answer,
    };
    if let Some(answer) = take_turn(&site.prepares, visitor.0) {
        return answer;
    }
    let Some(keys) = serde_json::from_slice::<SignupAsk>(&body)
        .ok()
        .and_then(read_keys)
    else {
        return bad();
    };
    let sealed = read_journal(&site, journal, move |local| {
        web_signup::prepare(local, &keys, now_ms())
    })
    .await;
    match sealed {
        Ok(made) => json(
            StatusCode::OK,
            &SignupAnswer {
                inception: to_sign(&made.inception),
                cert: to_sign(&made.cert),
                admit: to_sign(&made.admit),
            },
        ),
        Err(error) => problem_from(&error),
    }
}

/// `POST /j/<journal>/join`: take the three signed entries.
pub async fn hand_in(
    State(site): State<Arc<Site>>,
    ConnectInfo(visitor): ConnectInfo<crate::limits::Visitor>,
    Path(journal): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if site.writing != Writing::Anyone {
        return missing(&site);
    }
    let journal = match writable(&site, &journal, &headers, &body) {
        Ok(journal) => journal,
        Err(answer) => return *answer,
    };
    if let Some(answer) = take_turn(&site.signups, visitor.0) {
        return answer;
    }
    let Some(signed) = serde_json::from_slice::<JoinAsk>(&body)
        .ok()
        .and_then(read_signed)
    else {
        return bad();
    };
    let taken = use_journal(&site, journal, move |local| {
        web_signup::hand_in(local, &signed, now_ms())
    })
    .await;
    match taken {
        Ok((identity, went)) => {
            if let Some(sync) = &journal.sync_soon {
                sync.ask();
            }
            let answer = JoinAnswer {
                identity: id_to_hex(&identity),
                held: went == HandedIn::Held,
            };
            json(StatusCode::OK, &answer)
        }
        Err(error) => problem_from(&error),
    }
}

fn read_keys(asked: SignupAsk) -> Option<SignupKeys> {
    Some(SignupKeys {
        root: read_key(&asked.root)?,
        next_root_hash: id_from_hex(&asked.next_root_hash)?,
        device: read_key(&asked.device)?,
    })
}

fn read_signed(asked: JoinAsk) -> Option<SignupSigned> {
    Some(SignupSigned {
        inception: from_hex(&asked.inception)?,
        cert: from_hex(&asked.cert)?,
        admit: from_hex(&asked.admit)?,
    })
}

fn to_sign(prepared: &Prepared) -> ToSign {
    ToSign {
        id: id_to_hex(&prepared.id),
        seq: prepared.seq,
        prev: prepared.prev.as_ref().map(id_to_hex),
        entry: to_hex(&prepared.envelope),
    }
}
