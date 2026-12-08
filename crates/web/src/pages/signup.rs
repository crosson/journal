//! Signing up from the web (SPEC §4.4), only with `writing = anyone`: the
//! gateway seals a new identity and its web cert, then its join, which may
//! carry an invite; the browser signs them and hands all three back.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use journal_core::journal::Admission;
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::sign::now_ms;
use journal_daemon::web_signup;
use journal_daemon::web_write::{HandedIn, Prepared};
use serde::Serialize;

use super::writing::{bad, json, problem_from, take_turn, writable};
use super::{
    Site, UsesScript, missing, not_listed, page_without_ads, read_journal, refresh_identities,
    trouble, use_journal,
};
use crate::asks::{Admit, read_admit, read_join, read_signup};
use crate::html::escape;
use crate::settings::Writing;
use crate::shown::Shown;

/// Sign-ups each address, and everyone, may make each hour.
pub const SIGNUPS_EACH: u32 = 5;
pub const SIGNUPS_ALL: u32 = 100;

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
}

#[derive(Serialize)]
struct JoinAnswer {
    identity: String,
    held: bool,
}

/// `GET /j/<journal>/signup`: the sign-up page. The script makes the
/// words and keys. No ads (SPEC §3).
pub async fn signup_page(State(site): State<Arc<Site>>, Path(journal): Path<String>) -> Response {
    if site.writing != Writing::Anyone {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    let open = read_journal(&site, journal, |local| {
        Ok(local.store.state().current().knobs.admission == Admission::Open)
    })
    .await;
    let (main, script) = match open {
        Ok(true) => (signup_html(&site, journal), true),
        Ok(false) => (invite_only_html(&site, journal), false),
        Err(_) => return trouble(&site),
    };
    let mut response = not_listed(page_without_ads(&site, "Sign up", &main));
    if script {
        response.extensions_mut().insert(UsesScript);
    }
    response
}

fn signup_html(site: &Site, journal: &Shown) -> String {
    format!(
        "<h1 dir=\"auto\">Sign up</h1>\n\
         <p dir=\"auto\">Join <a href=\"{}/j/{}\">{}</a> here, with no app.</p>\n\
         <noscript><p>Signing up needs JavaScript. Reading works without it.</p></noscript>\n\
         {}\
         <script type=\"module\" src=\"{}/js/signup.js\"></script>",
        site.path,
        id_to_hex(&journal.id),
        escape(&journal.name),
        signup_box(site, journal, false),
        site.path,
    )
}

/// The words and the button that signs up, hidden until the script shows
/// them. The join page starts it itself, with its invite: `invited`.
pub(super) fn signup_box(site: &Site, journal: &Shown, invited: bool) -> String {
    let base = &site.path;
    let id = id_to_hex(&journal.id);
    let invited = match invited {
        true => " data-invited=\"1\"",
        false => "",
    };
    format!(
        "<p id=\"signup-problem\" class=\"problem\" hidden></p>\n\
         <div id=\"signup\" data-journal=\"{id}\" data-base=\"{base}\"{invited} hidden>\n\
         <p id=\"signup-as\" hidden><button id=\"signup-as-button\" type=\"button\"></button> \
         <span class=\"quiet\">This browser signed up on this site already.</span></p>\n\
         <div id=\"signup-start\">\n\
         <p>Your keys are made here, in this browser. While you use this page, you trust this site; \
         the Journal app doesn't need that. You can move to the app later with your 24 words.</p>\n\
         <p><button id=\"signup-make\" type=\"button\">Make my 24 words</button></p>\n\
         </div>\n\
         <div id=\"signup-words\" hidden>\n\
         <h2>Your 24 words</h2>\n\
         <p>Save these somewhere safe: on paper, or in a password manager. They are the only way back in, \
         and how you move to the app. This site never sees them, so it can't show them again.</p>\n\
         <p id=\"signup-seed\" class=\"seed-words\"></p>\n\
         <p><button id=\"signup-saved\" type=\"button\">I've saved them</button> \
         <button id=\"signup-copy\" type=\"button\" class=\"link\">Copy</button></p>\n\
         </div>\n\
         <p id=\"signup-state\" aria-live=\"polite\"></p>\n\
         <p id=\"signup-done\" hidden><a href=\"{base}/j/{id}\">Go to {name}</a></p>\n\
         </div>\n",
        name = escape(&journal.name),
    )
}

fn invite_only_html(site: &Site, journal: &Shown) -> String {
    format!(
        "<h1 dir=\"auto\">Sign up</h1>\n\
         <p dir=\"auto\"><a href=\"{}/j/{}\">{}</a> takes new people by invite only. \
         Ask someone in it for an invite link.</p>",
        site.path,
        id_to_hex(&journal.id),
        escape(&journal.name),
    )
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
    let journal = &journal;
    if let Some(answer) = take_turn(&site.prepares, visitor.0) {
        return answer;
    }
    let Some(keys) = read_signup(&body) else {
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
            },
        ),
        Err(error) => problem_from(&error),
    }
}

/// `POST /j/<journal>/admit`: seal the join for a new identity.
pub async fn prepare_admit(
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
    let journal = &journal;
    if let Some(answer) = take_turn(&site.prepares, visitor.0) {
        return answer;
    }
    let Some(Admit {
        identity,
        device,
        invite,
    }) = read_admit(&body)
    else {
        return bad();
    };
    let sealed = read_journal(&site, journal, move |local| {
        web_signup::prepare_admit(local, &identity, &device, invite)
    })
    .await;
    match sealed {
        Ok(made) => json(StatusCode::OK, &to_sign(&made)),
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
    let journal = &journal;
    if let Some(answer) = take_turn(&site.signups, visitor.0) {
        return answer;
    }
    let Some(signed) = read_join(&body) else {
        return bad();
    };
    let taken = use_journal(&site, journal, move |local| {
        web_signup::hand_in(local, &signed, now_ms())
    })
    .await;
    match taken {
        Ok(taken) => {
            refresh_identities(&site).await;
            journal.announce(&[taken.admit]);
            // The new identity log isn't announced; a sync carries it.
            if let Some(sync) = &journal.sync_soon {
                sync.ask();
            }
            let answer = JoinAnswer {
                identity: id_to_hex(&taken.identity),
                held: taken.went == HandedIn::Held,
            };
            json(StatusCode::OK, &answer)
        }
        Err(error) => problem_from(&error),
    }
}

fn to_sign(prepared: &Prepared) -> ToSign {
    ToSign {
        id: id_to_hex(&prepared.id),
        seq: prepared.seq,
        prev: prepared.prev.as_ref().map(id_to_hex),
        entry: to_hex(&prepared.envelope),
    }
}
