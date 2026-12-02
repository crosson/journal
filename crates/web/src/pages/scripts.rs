//! Our script files under `/js/`, only while writing is on: the browser's
//! key code, the seed words, and a pinned copy of noble's BLAKE3 and SHA-256 (see
//! js/noble/README.md). A fixed list: nothing else is served from here.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use journal_core::seed::english_words;

use super::{Site, missing};
use crate::settings::Writing;

/// Each served name, and its text.
pub const FILES: [(&str, &str); 13] = [
    ("keys.js", include_str!("../js/keys.js")),
    ("joinas.js", include_str!("../js/joinas.js")),
    ("join.js", include_str!("../js/join.js")),
    ("invite.js", include_str!("../js/invite.js")),
    ("signup.js", include_str!("../js/signup.js")),
    ("words.js", include_str!("../js/words.js")),
    ("noble/blake3.js", include_str!("../js/noble/blake3.js")),
    ("noble/blake2.js", include_str!("../js/noble/blake2.js")),
    ("noble/_blake.js", include_str!("../js/noble/_blake.js")),
    ("noble/_md.js", include_str!("../js/noble/_md.js")),
    ("noble/_u64.js", include_str!("../js/noble/_u64.js")),
    ("noble/utils.js", include_str!("../js/noble/utils.js")),
    ("noble/sha2.js", include_str!("../js/noble/sha2.js")),
];

/// `GET /js/<name>` and `GET /js/noble/<name>`.
pub async fn script_file(State(site): State<Arc<Site>>, Path(name): Path<String>) -> Response {
    serve(&site, &name)
}

pub async fn noble_file(State(site): State<Arc<Site>>, Path(name): Path<String>) -> Response {
    serve(&site, &format!("noble/{name}"))
}

fn serve(site: &Site, name: &str) -> Response {
    if site.writing == Writing::Off {
        return missing(site);
    }
    let Some((_, text)) = FILES.iter().find(|(file, _)| *file == name) else {
        return missing(site);
    };
    let kind = [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")];
    (kind, *text).into_response()
}

/// What `js/words.js` must hold: the BIP39 English words, from the same
/// list the app uses. A test checks the file against this.
pub fn words_js() -> String {
    let quoted: Vec<String> = english_words().iter().map(|w| format!("\"{w}\"")).collect();
    format!(
        "// The BIP39 English words. Made from the app's list; a test checks it.\nexport const WORDS = [{}];\n",
        quoted.join(",")
    )
}
