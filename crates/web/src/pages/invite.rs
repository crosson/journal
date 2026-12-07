//! The invite page (SPEC §4.4), as in the app: how many people, then the
//! web invite link and Copy. The script makes the secret; only the invite
//! key's public half reaches the site. No ads.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::Response;
use journal_daemon::hex::id_to_hex;

use super::{Site, UsesScript, missing, not_listed, page_without_ads};
use crate::html::escape;
use crate::settings::Writing;

/// `GET /j/<journal>/invite`, while writing is on.
pub async fn invite_page(State(site): State<Arc<Site>>, Path(journal): Path<String>) -> Response {
    if site.writing == Writing::Off {
        return missing(&site);
    }
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    let base = &site.path;
    let id = id_to_hex(&journal.id);
    let sign_up = match site.writing {
        Writing::Anyone => format!(" · <a href=\"{base}/j/{id}/signup\">Sign up</a>"),
        _ => String::new(),
    };
    let main = format!(
        "<h1 dir=\"auto\">Invite someone</h1>\n\
         <p dir=\"auto\">To <a href=\"{base}/j/{id}\">{name}</a>.</p>\n\
         <noscript><p>Inviting needs JavaScript. Reading works without it.</p></noscript>\n\
         <p id=\"invite-problem\" class=\"problem\" hidden></p>\n\
         <p id=\"invite-unpaired\" hidden><span id=\"invite-unpaired-why\"></span> \
         <a href=\"{base}/j/{id}/pair\">Post from this browser</a>{sign_up}</p>\n\
         <div id=\"invite\" data-journal=\"{id}\" data-base=\"{base}\" data-public=\"{public}\" hidden>\n\
         <p id=\"invite-who\" class=\"quiet\"></p>\n\
         <p class=\"quiet\">Anyone with the link can join, as many times as it allows. \
         Send it only to the people you invite.</p>\n\
         <p><select id=\"invite-uses\" aria-label=\"How many people\">\
         <option value=\"1\">For 1 person</option>\
         <option value=\"5\">For 5 people</option>\
         <option value=\"25\">For 25 people</option></select> \
         <button id=\"invite-make\" type=\"button\">Make an invite</button></p>\n\
         <div id=\"invite-made\" hidden>\n\
         <p><code id=\"invite-link\" class=\"invite-link\"></code></p>\n\
         <p><button id=\"invite-copy\" type=\"button\" class=\"link\">Copy</button></p>\n\
         </div>\n\
         <p id=\"invite-state\" aria-live=\"polite\"></p>\n\
         </div>\n\
         <script type=\"module\" src=\"{base}/js/invite.js\"></script>",
        name = escape(&journal.name),
        public = escape(&site.public),
    );
    let mut response = not_listed(page_without_ads(&site, "Invite someone", &main));
    response.extensions_mut().insert(UsesScript);
    response
}
