//! The join page for a web invite link (SPEC §4.4):
//! `/j/<journal>/join#invite=…&entry=…`. Browsers don't send the part
//! after `#`, so the secret never reaches the site. The script offers:
//! join as you, if this browser signed up here; sign up here; or the app
//! link to paste. No ads.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::Response;
use journal_daemon::hex::id_to_hex;
use journal_daemon::links::peers_link;

use super::signup::signup_box;
use super::{Site, UsesScript, missing, not_listed, page_without_ads, read_journal, trouble};
use crate::html::escape;
use crate::settings::Writing;
use crate::shown::Shown;

/// The app link names this many of the journal's peers.
const LINK_PEERS: usize = 3;

pub async fn join_page(State(site): State<Arc<Site>>, Path(journal): Path<String>) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let link = read_journal(&site, journal, |local| {
        let peers: Vec<[u8; 32]> = local.peers.ids().into_iter().take(LINK_PEERS).collect();
        Ok(peers_link(&local.store, &peers))
    })
    .await;
    let Ok(app_link) = link else {
        return trouble(&site);
    };
    let main = join_html(&site, journal, &app_link);
    let mut response = not_listed(page_without_ads(&site, "Join", &main));
    response.extensions_mut().insert(UsesScript);
    response
}

fn join_html(site: &Site, journal: &Shown, app_link: &str) -> String {
    let base = &site.path;
    let id = id_to_hex(&journal.id);
    let anyone = site.writing == Writing::Anyone;
    let sign_up = match anyone {
        true => {
            "<p id=\"join-new\" hidden><button id=\"join-signup\" type=\"button\">Sign up here</button> \
                 <span class=\"quiet\">with no app</span></p>\n"
        }
        false => "",
    };
    let signup = match anyone {
        true => signup_box(site, journal, true),
        false => String::new(),
    };
    format!(
        "<h1 dir=\"auto\">Join <a href=\"{base}/j/{id}\">{name}</a></h1>\n\
         <noscript><p>Joining needs JavaScript. Reading works without it.</p></noscript>\n\
         <p id=\"join-problem\" class=\"problem\" hidden></p>\n\
         <div id=\"join\" data-journal=\"{id}\" data-base=\"{base}\" data-app-link=\"{app_link}\" hidden>\n\
         <p id=\"join-as\" hidden><button id=\"join-as-button\" type=\"button\"></button></p>\n\
         {sign_up}\
         <div id=\"join-app\">\n\
         <h2>Or use the app</h2>\n\
         <p>In the Journal app, choose <b>Join</b> and paste this link:</p>\n\
         <p><code id=\"join-app-link\" class=\"invite-link\"></code></p>\n\
         <p><button id=\"join-app-copy\" type=\"button\" class=\"link\">Copy</button></p>\n\
         </div>\n\
         <p id=\"join-state\" aria-live=\"polite\"></p>\n\
         <p id=\"join-done\" hidden><a href=\"{base}/j/{id}\">Go to {name}</a></p>\n\
         </div>\n\
         {signup}\
         <script type=\"module\" src=\"{base}/js/join.js\"></script>",
        name = escape(&journal.name),
        app_link = escape(app_link),
    )
}
