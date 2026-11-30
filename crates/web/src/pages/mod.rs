//! The pages, and the safety headers every answer carries.

mod journal;
mod parts;
mod post;

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::map_response;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;

use journal_daemon::DaemonError;
use journal_daemon::hex::{id_from_hex, id_to_hex};
use journal_sync::session::Local;

use crate::html::escape;
use crate::shown::Shown;

const STYLE: &str = include_str!("../style.css");

/// Nothing may load, run, or frame a page, but our own style sheet.
const CSP: &str = "default-src 'none'; style-src 'self'; base-uri 'none'; \
                   form-action 'none'; frame-ancestors 'none'";

/// What every page needs.
pub struct Site {
    pub name: String,
    /// Empty, or like "/forum" (see `Settings`).
    pub path: String,
    pub journals: Vec<Shown>,
}

impl Site {
    /// The shown journal with this ID, in hex. Others don't exist here.
    fn journal(&self, id: &str) -> Option<&Shown> {
        let id = id_from_hex(id)?;
        self.journals.iter().find(|j| j.id == id)
    }
}

pub fn router(site: Arc<Site>) -> Router {
    let path = site.path.clone();
    let front = format!("{path}/");
    let mut router = Router::new()
        .route(&front, get(front_page))
        .route(&format!("{path}/style.css"), get(style))
        .route(&format!("{path}/j/{{journal}}"), get(journal::journal_page))
        .route(
            &format!("{path}/j/{{journal}}/t/{{topic}}"),
            get(journal::topic_page),
        )
        .route(
            &format!("{path}/j/{{journal}}/p/{{post}}"),
            get(post::post_page),
        );
    if !path.is_empty() {
        router = router.route(&path, get(|| async move { Redirect::permanent(&front) }));
    }
    router
        .fallback(not_found)
        .layer(map_response(add_safety_headers))
        .with_state(site)
}

async fn add_safety_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    // Deleted words must not live on in a cache (SPEC §9.6).
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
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
    for journal in &site.journals {
        main.push_str(&journal_item(&site, journal));
    }
    if site.journals.is_empty() {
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

/// The journal's name and what it is about, at the top of its pages.
fn journal_head(site: &Site, journal: &Shown, archived: bool) -> String {
    let note = match archived {
        true => "<p class=\"quiet\">This journal is archived: it is read-only.</p>",
        false => "",
    };
    format!(
        "<h1 dir=\"auto\"><a href=\"{}/j/{}\">{}</a></h1>\n<p dir=\"auto\">{}</p>\n{note}\n",
        site.path,
        id_to_hex(&journal.id),
        escape(&journal.name),
        escape(&journal.description)
    )
}

/// Read a journal away from the web threads: sync may hold its lock.
async fn read_journal<T: Send + 'static>(
    journal: &Shown,
    read: impl FnOnce(&Local) -> Result<T, DaemonError> + Send + 'static,
) -> Result<T, DaemonError> {
    let local = journal.local.clone();
    let crashed = || DaemonError::Network("a sync crashed".to_string());
    tokio::task::spawn_blocking(move || {
        let local = local.lock().map_err(|_| crashed())?;
        read(&local)
    })
    .await
    .map_err(|_| crashed())?
}

async fn style() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE)
}

/// A page around `main`, which is already safe HTML.
fn page(site: &Site, title: &str, main: &str) -> Response {
    let title = escape(title);
    let name = escape(&site.name);
    let path = &site.path;
    Html(format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<link rel=\"stylesheet\" href=\"{path}/style.css\">\n\
         </head>\n<body>\n<header><a href=\"{path}/\">{name}</a></header>\n\
         <main>\n{main}\n</main>\n</body>\n</html>\n"
    ))
    .into_response()
}
