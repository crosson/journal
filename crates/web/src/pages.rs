//! The pages, and the safety headers every answer carries.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::map_response;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;

use crate::html::escape;
use crate::shown::Shown;

const STYLE: &str = include_str!("style.css");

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

pub fn router(site: Arc<Site>) -> Router {
    let path = site.path.clone();
    let front = format!("{path}/");
    let mut router = Router::new()
        .route(&front, get(front_page))
        .route(&format!("{path}/style.css"), get(style));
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

async fn front_page(State(site): State<Arc<Site>>) -> Html<String> {
    let mut main = String::new();
    for journal in &site.journals {
        main.push_str(&journal_item(journal));
    }
    if site.journals.is_empty() {
        main.push_str("<p class=\"quiet\">There are no journals here yet.</p>");
    }
    Html(whole_page(&site, &main))
}

fn journal_item(journal: &Shown) -> String {
    format!(
        "<section><h2>{}</h2><p>{}</p></section>\n",
        escape(&journal.name),
        escape(&journal.description)
    )
}

async fn not_found(State(site): State<Arc<Site>>) -> impl IntoResponse {
    let main = "<p>There is no such page.</p>";
    (StatusCode::NOT_FOUND, Html(whole_page(&site, main)))
}

async fn style() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE)
}

/// A page around `main`, which is already safe HTML.
fn whole_page(site: &Site, main: &str) -> String {
    let name = escape(&site.name);
    let path = &site.path;
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{name}</title>\n<link rel=\"stylesheet\" href=\"{path}/style.css\">\n\
         </head>\n<body>\n<header><a href=\"{path}/\">{name}</a></header>\n\
         <main>\n{main}\n</main>\n</body>\n</html>\n"
    )
}
