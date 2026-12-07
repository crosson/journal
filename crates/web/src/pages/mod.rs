//! The pages, and the safety headers every answer carries.

mod entry;
mod invite;
mod join;
mod journal;
pub mod pairing;
mod parts;
mod post;
mod renew;
pub mod scripts;
mod search;
mod signup;
mod writing;

pub use writing::MAX_WRITE_BYTES;

use std::io;
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::map_response_with_state;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};

use journal_core::Id;
use journal_daemon::DaemonError;
use journal_daemon::hex::{id_from_hex, id_to_hex, short};
use journal_sync::session::Local;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::ads::{self, Ads};
use crate::hourly::HourlyCap;
use crate::html::escape;
use crate::limits::{LimitedListener, Limits, Visitor};
use crate::look::Look;
use crate::settings::Writing;
use crate::shown::Shown;

const STYLE: &str = include_str!("../style.css");

/// Nothing may load, run, or frame a page, but our own style sheet.
const CSP: &str = "default-src 'none'; style-src 'self'; base-uri 'none'; \
                   form-action 'self'; frame-ancestors 'none'";

/// Added when there are ads: a page may hold their boxes, and only ours.
const CSP_FOR_ADS: &str = "; frame-src 'self'";

/// Added on the few pages that run our one script (SPEC §3).
const CSP_FOR_SCRIPT: &str = "; script-src 'self'; connect-src 'self'";

/// Marks an answer that is an ad, for its own safety headers.
#[derive(Clone)]
struct AdBox;

/// Marks a page that runs our script.
#[derive(Clone)]
struct UsesScript;

/// Reads wait for the journal's lock on a thread of their own, and go on
/// even if the visitor hangs up. More than this wait their turn first.
pub const MAX_READS: usize = 16;

/// Entries each address, and everyone, may have prepared each hour.
pub const PREPARES_EACH: u32 = 120;
pub const PREPARES_ALL: u32 = 2_000;
/// And hand in.
pub const HAND_INS_EACH: u32 = 30;
pub const HAND_INS_ALL: u32 = 500;

/// What every page needs.
pub struct Site {
    pub name: String,
    /// Empty, or like "/forum" (see `Settings`).
    pub path: String,
    /// The journals shown. More come as journals not reached yet are.
    journals: RwLock<Vec<Arc<Shown>>>,
    /// Listed journals no peer answered for yet.
    waiting: RwLock<Vec<Id>>,
    pub look: Look,
    pub ads: Ads,
    /// Off unless the operator turned writing on (SPEC §3).
    pub writing: Writing,
    /// Like "https://forum.example.com". Write requests must come from it.
    pub public: String,
    /// Entries prepared, and handed in, each hour.
    pub prepares: HourlyCap,
    pub hand_ins: HourlyCap,
    /// Sign-ups each hour (SPEC §3).
    pub signups: HourlyCap,
    /// The site's own sync node. App links name it first: it is always up.
    pub node: Option<[u8; 32]>,
    /// Lets one search run at a time.
    searching: Arc<Semaphore>,
    /// Lets so many reads wait or run at once.
    reading: Arc<Semaphore>,
}

impl Site {
    pub fn new(name: &str, path: &str, journals: Vec<Shown>, look: Look, ads: Ads) -> Site {
        Site {
            name: name.to_string(),
            path: path.to_string(),
            journals: RwLock::new(journals.into_iter().map(Arc::new).collect()),
            waiting: RwLock::new(Vec::new()),
            look,
            ads,
            writing: Writing::Off,
            public: String::new(),
            prepares: HourlyCap::new(PREPARES_EACH, PREPARES_ALL),
            hand_ins: HourlyCap::new(HAND_INS_EACH, HAND_INS_ALL),
            signups: HourlyCap::new(signup::SIGNUPS_EACH, signup::SIGNUPS_ALL),
            node: None,
            searching: Arc::new(Semaphore::new(1)),
            reading: Arc::new(Semaphore::new(MAX_READS)),
        }
    }

    /// The turns reads take. Tests look at it.
    pub fn reads(&self) -> Arc<Semaphore> {
        self.reading.clone()
    }

    /// The turn each search takes. Tests hold it to make search busy.
    pub fn searches(&self) -> Arc<Semaphore> {
        self.searching.clone()
    }

    /// The shown journal with this ID, in hex. Others don't exist here.
    pub fn journal(&self, id: &str) -> Option<Arc<Shown>> {
        let id = id_from_hex(id)?;
        self.journals().into_iter().find(|j| j.id == id)
    }

    pub fn journals(&self) -> Vec<Arc<Shown>> {
        self.journals.read().map(|j| j.clone()).unwrap_or_default()
    }

    /// Show a journal that was just reached.
    pub fn show(&self, journal: Shown) {
        let id = journal.id;
        if let Ok(mut journals) = self.journals.write()
            && !journals.iter().any(|j| j.id == id)
        {
            journals.push(Arc::new(journal));
        }
        if let Ok(mut waiting) = self.waiting.write() {
            waiting.retain(|w| *w != id);
        }
    }

    /// The journals no peer answered for yet.
    pub fn set_waiting(&self, ids: Vec<Id>) {
        if let Ok(mut waiting) = self.waiting.write() {
            *waiting = ids;
        }
    }

    pub fn waiting(&self) -> Vec<Id> {
        self.waiting.read().map(|w| w.clone()).unwrap_or_default()
    }
}

/// Serve the site until something stops it.
pub async fn serve(listener: TcpListener, site: Arc<Site>, limits: Limits) -> io::Result<()> {
    let app = router(site).into_make_service_with_connect_info::<Visitor>();
    axum::serve(LimitedListener::new(listener, limits), app).await
}

/// The app link names this many peers.
const LINK_PEERS: usize = 3;

/// The journal's link for the app: this site's node first, then a few
/// others it knows.
pub(super) fn app_link(local: &Local, node: Option<[u8; 32]>) -> String {
    let others = local.peers.ids().into_iter().filter(|p| Some(*p) != node);
    let peers: Vec<[u8; 32]> = node.into_iter().chain(others).take(LINK_PEERS).collect();
    journal_daemon::links::peers_link(&local.store, &peers)
}

pub fn router(site: Arc<Site>) -> Router {
    let path = site.path.clone();
    let front = format!("{path}/");
    let mut router = Router::new()
        .route(&front, get(front_page))
        .route(&format!("{path}/style.css"), get(style))
        .route(&format!("{path}/site.css"), get(site_style))
        .route(&format!("{path}/ad/{{slot}}"), get(ad))
        .route(&format!("{path}/j/{{journal}}"), get(journal::journal_page))
        .route(
            &format!("{path}/j/{{journal}}/t/{{topic}}"),
            get(journal::topic_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/search"),
            get(search::search_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/p/{{post}}"),
            get(post::post_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/key/{{key}}"),
            get(pairing::key_check),
        )
        .route(
            &format!("{path}/j/{{journal}}/pair"),
            get(pairing::pair_page),
        )
        .route(&format!("{path}/web.js"), get(pairing::script))
        .route(&format!("{path}/js/{{name}}"), get(scripts::script_file))
        .route(
            &format!("{path}/js/noble/{{name}}"),
            get(scripts::noble_file),
        )
        .route(
            &format!("{path}/j/{{journal}}/write"),
            get(writing::write_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/prepare"),
            post(writing::prepare),
        )
        .route(
            &format!("{path}/j/{{journal}}/send"),
            post(writing::hand_in),
        )
        .route(
            &format!("{path}/j/{{journal}}/signup"),
            get(signup::signup_page).post(signup::prepare),
        )
        .route(
            &format!("{path}/j/{{journal}}/invite"),
            get(invite::invite_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/admit"),
            post(signup::prepare_admit),
        )
        .route(
            &format!("{path}/j/{{journal}}/join"),
            get(join::join_page).post(signup::hand_in),
        )
        .route(&format!("{path}/j/{{journal}}/renew"), post(renew::prepare))
        .route(
            &format!("{path}/j/{{journal}}/renewed"),
            post(renew::hand_in),
        );
    if !path.is_empty() {
        router = router.route(&path, get(|| async move { Redirect::permanent(&front) }));
    }
    router
        .fallback(not_found)
        .layer(map_response_with_state(site.clone(), add_safety_headers))
        .with_state(site)
}

async fn add_safety_headers(State(site): State<Arc<Site>>, mut response: Response) -> Response {
    let is_ad = response.extensions().get::<AdBox>().is_some();
    let uses_script = response.extensions().get::<UsesScript>().is_some();
    let headers = response.headers_mut();
    // One request each, so a connection can be short (see `limits`).
    headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
    // Deleted words must not live on in a cache (SPEC §9.6).
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let mut csp = match is_ad {
        true => ads::csp(),
        false => CSP.to_string(),
    };
    if !is_ad && site.ads.any() {
        csp.push_str(CSP_FOR_ADS);
    }
    if uses_script && !is_ad {
        csp.push_str(CSP_FOR_SCRIPT);
    }
    if let Ok(csp) = HeaderValue::from_str(&csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, csp);
    }
    if !is_ad {
        // Else a tab an ad opened could send the reader's page elsewhere.
        headers.insert(
            HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        );
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

async fn front_page(State(site): State<Arc<Site>>) -> Response {
    let mut main = String::new();
    let journals = site.journals();
    for journal in &journals {
        main.push_str(&journal_item(&site, journal));
    }
    let waiting = site.waiting();
    for id in &waiting {
        main.push_str(&waiting_item(&site, id));
    }
    if journals.is_empty() && waiting.is_empty() {
        main.push_str("<p class=\"quiet\">There are no journals here yet.</p>");
    }
    page(&site, &site.name, &main)
}

fn journal_item(site: &Site, journal: &Shown) -> String {
    format!(
        "<section><h2 dir=\"auto\"><a href=\"{}/j/{}\">{}</a></h2><p dir=\"auto\">{}</p></section>\n",
        site.path,
        id_to_hex(&journal.id),
        escape(&journal.name),
        escape(&journal.description)
    )
}

/// A listed journal we haven't fetched, so we know only its ID.
fn waiting_item(site: &Site, id: &Id) -> String {
    format!(
        "<section><h2><a href=\"{}/j/{}\">{}</a></h2><p class=\"quiet\">{NOT_REACHED}</p></section>\n",
        site.path,
        id_to_hex(id),
        short(id)
    )
}

const NOT_REACHED: &str = "Not reached yet. We keep trying to fetch it.";

/// The page of a listed journal we haven't fetched yet.
fn not_reached(site: &Site) -> Response {
    let main = format!("<p>{NOT_REACHED} Please come back later.</p>");
    (
        StatusCode::SERVICE_UNAVAILABLE,
        page(site, "Not reached yet", &main),
    )
        .into_response()
}

async fn not_found(State(site): State<Arc<Site>>) -> Response {
    missing(&site)
}

fn missing(site: &Site) -> Response {
    let main = "<p>There is no such page.</p>";
    (StatusCode::NOT_FOUND, page(site, "Not found", main)).into_response()
}

/// Something broke on our side. It says no more than that.
fn trouble(site: &Site) -> Response {
    let main = "<p>Something went wrong. Please try again later.</p>";
    let status = StatusCode::INTERNAL_SERVER_ERROR;
    (status, page(site, "Trouble", main)).into_response()
}

/// Ask search engines not to list this answer.
fn not_listed(mut response: Response) -> Response {
    response.headers_mut().insert(
        HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex"),
    );
    response
}

/// The journal's name, what it is about, and a search box, at the top of
/// its pages. `searched` is what was searched for, if anything.
fn journal_head(site: &Site, journal: &Shown, archived: bool, searched: &str) -> String {
    let note = match archived {
        true => "<p class=\"quiet\">This journal is archived: it is read-only.</p>",
        false => "",
    };
    let pair = match site.writing {
        Writing::Off => String::new(),
        Writing::Paired => format!(
            "<p><a href=\"{0}/j/{1}/pair\">Post from this browser</a> · \
             <a href=\"{0}/j/{1}/invite\">Invite someone</a></p>\n",
            site.path,
            id_to_hex(&journal.id)
        ),
        Writing::Anyone => format!(
            "<p><a href=\"{0}/j/{1}/signup\">Sign up</a> · \
             <a href=\"{0}/j/{1}/pair\">Post from this browser</a> · \
             <a href=\"{0}/j/{1}/invite\">Invite someone</a></p>\n",
            site.path,
            id_to_hex(&journal.id)
        ),
    };
    format!(
        "<h1 dir=\"auto\"><a href=\"{}/j/{}\">{}</a></h1>\n<p dir=\"auto\">{}</p>\n{note}\n{pair}\
         <form action=\"{}/j/{}/search\" role=\"search\">\
         <input type=\"search\" name=\"q\" maxlength=\"100\" aria-label=\"Search this journal\" \
         placeholder=\"Search this journal\" value=\"{}\"> <button>Search</button></form>\n",
        site.path,
        id_to_hex(&journal.id),
        escape(&journal.name),
        escape(&journal.description),
        site.path,
        id_to_hex(&journal.id),
        escape(searched)
    )
}

/// A link to the write page, if writing is on and the journal isn't
/// archived. `what` is "topic" or "post".
fn write_link(
    site: &Site,
    journal: &Shown,
    archived: bool,
    what: &str,
    id: &Id,
    words: &str,
) -> String {
    if site.writing == Writing::Off || archived {
        return String::new();
    }
    format!(
        "<p class=\"write-link\"><a href=\"{}/j/{}/write?{what}={}\">{words}</a></p>\n",
        site.path,
        id_to_hex(&journal.id),
        id_to_hex(id)
    )
}

/// Read a journal away from the web threads: sync may hold its lock.
async fn read_journal<T: Send + 'static>(
    site: &Site,
    journal: &Shown,
    read: impl FnOnce(&Local) -> Result<T, DaemonError> + Send + 'static,
) -> Result<T, DaemonError> {
    use_journal(site, journal, move |local| read(local)).await
}

/// Like `read_journal`, for a change.
async fn use_journal<T: Send + 'static>(
    site: &Site,
    journal: &Shown,
    work: impl FnOnce(&mut Local) -> Result<T, DaemonError> + Send + 'static,
) -> Result<T, DaemonError> {
    let local = journal.local.clone();
    let crashed = || DaemonError::Network("a sync crashed".to_string());
    let waited = site.reading.clone().acquire_owned().await;
    let turn = waited.map_err(|_| crashed())?;
    tokio::task::spawn_blocking(move || {
        let _turn = turn;
        let mut local = local.lock().map_err(|_| crashed())?;
        work(&mut local)
    })
    .await
    .map_err(|_| crashed())?
}

/// A sign-up or a renewal changed the shared identity folder. Every journal
/// here reads it again, so each one knows the new log at once, not only
/// after its next sync. A journal that can't is no worse off than before.
async fn refresh_identities(site: &Site) {
    for journal in site.journals() {
        let _ = use_journal(site, &journal, |local| {
            let fresh = local.identity_store.load_all()?;
            if fresh != local.identities {
                local.identities = fresh;
                local.store.recheck(&local.identities)?;
            }
            Ok(())
        })
        .await;
    }
}

async fn style() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE)
}

/// The operator's style sheet, if there is one.
async fn site_style(State(site): State<Arc<Site>>) -> Response {
    if site.look.css.is_empty() {
        return missing(&site);
    }
    let kind = [(header::CONTENT_TYPE, "text/css; charset=utf-8")];
    (kind, site.look.css.clone()).into_response()
}

/// What goes in an ad's box.
async fn ad(State(site): State<Arc<Site>>, Path(slot): Path<String>) -> Response {
    let Some(html) = site.ads.html(&slot) else {
        return missing(&site);
    };
    let mut response = Html(ads::document(html)).into_response();
    response.extensions_mut().insert(AdBox);
    not_listed(response)
}

/// A page around `main`, which is already safe HTML.
fn page(site: &Site, title: &str, main: &str) -> Response {
    page_with(site, title, main, true)
}

/// For pages where ads may not go: pairing and, later, sign-up (SPEC §3).
fn page_without_ads(site: &Site, title: &str, main: &str) -> Response {
    page_with(site, title, main, false)
}

fn page_with(site: &Site, title: &str, main: &str, with_ads: bool) -> Response {
    let title = escape(title);
    let name = escape(&site.name);
    let path = &site.path;
    let own_style = match site.look.css.is_empty() {
        true => String::new(),
        false => format!("<link rel=\"stylesheet\" href=\"{path}/site.css\">\n"),
    };
    let Look { header, footer, .. } = &site.look;
    let [top, side, bottom] = ["top", "side", "bottom"].map(|slot| match with_ads {
        true => site.ads.frame(path, slot),
        false => String::new(),
    });
    Html(format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<link rel=\"stylesheet\" href=\"{path}/style.css\">\n\
         {own_style}</head>\n<body>\n{header}<header><a href=\"{path}/\">{name}</a></header>\n\
         {top}<main>\n{main}\n</main>\n{side}{bottom}{footer}</body>\n</html>\n"
    ))
    .into_response()
}
