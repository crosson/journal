//! Searching one journal. A search is the costliest thing a visitor can
//! ask for, so words are capped and one search runs at a time.

use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use journal_daemon::DaemonError;
use journal_daemon::hex::id_to_hex;
use journal_daemon::read::{self, PAGE_SIZE, SearchItem, SearchPage};
use journal_daemon::sign::now_ms;
use journal_store::{JournalStore, MATCH_END, MATCH_START, SearchOrder};

use super::parts::person;
use super::{Site, journal_head, missing, not_listed, page, read_journal, trouble};
use crate::html::escape;
use crate::names::Names;
use crate::query::{decode, encode};
use crate::shown::Shown;
use crate::time::ago;

const MAX_CHARS: usize = 100;
const MAX_WORDS: usize = 8;

/// How a search is asked for: `?q=words&order=newest&start=50`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ask {
    text: String,
    newest: bool,
    start: u32,
}

impl Ask {
    fn read(query: Option<&str>) -> Ask {
        let mut ask = Ask {
            text: String::new(),
            newest: false,
            start: 0,
        };
        for pair in query.unwrap_or("").split('&') {
            match pair.split_once('=') {
                Some(("q", text)) => ask.text = capped(&decode(text)),
                Some(("order", name)) => ask.newest = name == "newest",
                Some(("start", number)) => ask.start = number.parse().unwrap_or(0),
                _ => {}
            }
        }
        ask
    }

    /// As a query in safe HTML.
    fn query(&self) -> String {
        let order = if self.newest { "newest" } else { "best" };
        format!(
            "?q={}&amp;order={order}&amp;start={}",
            encode(&self.text),
            self.start
        )
    }

    fn order(&self) -> SearchOrder {
        match self.newest {
            true => SearchOrder::Newest,
            false => SearchOrder::Best,
        }
    }
}

/// The first few words.
fn capped(text: &str) -> String {
    let short: String = text.chars().take(MAX_CHARS).collect();
    let words: Vec<&str> = short.split_whitespace().take(MAX_WORDS).collect();
    words.join(" ")
}

pub async fn search_page(
    State(site): State<Arc<Site>>,
    Path(journal): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(journal) = site.journal(&journal) else {
        return missing(&site);
    };
    let journal = &journal;
    let ask = Ask::read(query.as_deref());
    let response = match ask.text.is_empty() {
        true => page(&site, "Search", &journal_head(&site, journal, false, "")),
        false => found_page(&site, journal, ask).await,
    };
    not_listed(response)
}

async fn found_page(site: &Site, journal: &Shown, ask: Ask) -> Response {
    let Ok(turn) = site.searching.clone().try_acquire_owned() else {
        return busy(site, journal, &ask);
    };
    let now = now_ms();
    let cache = journal.names.clone();
    let asked = ask.clone();
    let read = read_journal(site, journal, move |local| {
        // Held until the search ends, even if the visitor goes away.
        let _turn = turn;
        contents(&local.store, &asked, cache.get(local), now)
    });
    let Ok(contents) = read.await else {
        return trouble(site);
    };
    let here = Here {
        base: format!("{}/j/{}", site.path, id_to_hex(&journal.id)),
        ask,
        now,
    };
    let main = format!(
        "{}{}",
        journal_head(site, journal, contents.archived, &here.ask.text),
        results_html(&contents, &here)
    );
    page(site, &format!("Search: {}", here.ask.text), &main)
}

fn busy(site: &Site, journal: &Shown, ask: &Ask) -> Response {
    let main = format!(
        "{}<p>Search is busy. Please try again in a moment.</p>",
        journal_head(site, journal, false, &ask.text)
    );
    let status = StatusCode::SERVICE_UNAVAILABLE;
    (status, page(site, "Search", &main)).into_response()
}

struct Contents {
    found: SearchPage,
    archived: bool,
    names: Names,
}

fn contents(
    store: &JournalStore,
    ask: &Ask,
    names: Names,
    now: u64,
) -> Result<Contents, DaemonError> {
    let start = usize::try_from(ask.start).unwrap_or(usize::MAX);
    Ok(Contents {
        found: read::search(store, &ask.text, ask.order(), start, now)?,
        archived: read::archived(store).is_some(),
        names,
    })
}

struct Here {
    /// The journal's own address.
    base: String,
    ask: Ask,
    now: u64,
}

impl Here {
    fn link(&self, ask: &Ask, words: &str) -> String {
        format!(
            "<a href=\"{}/search{}\" rel=\"nofollow\">{words}</a>",
            self.base,
            ask.query()
        )
    }
}

fn results_html(contents: &Contents, here: &Here) -> String {
    let mut out = order_links(here);
    let results = &contents.found.results;
    if results.is_empty() {
        out.push_str(
            "<p class=\"quiet\">Nothing found. Hidden and removed words are never searched.</p>\n",
        );
    } else {
        out.push_str("<ul class=\"posts\">\n");
        for item in results {
            out.push_str(&result_row(item, &contents.names, here));
        }
        out.push_str("</ul>\n");
    }
    out.push_str(&page_links(contents.found.more, here));
    out
}

fn order_links(here: &Here) -> String {
    let mut links = Vec::new();
    for (newest, words) in [(false, "Best match"), (true, "Newest")] {
        let ask = Ask {
            text: here.ask.text.clone(),
            newest,
            start: 0,
        };
        links.push(match newest == here.ask.newest {
            true => format!("<b>{words}</b>"),
            false => here.link(&ask, words),
        });
    }
    format!("<p class=\"quiet sorts\">Sort: {}</p>\n", links.join(" · "))
}

fn page_links(more: bool, here: &Here) -> String {
    let page = u32::try_from(PAGE_SIZE).unwrap_or(u32::MAX);
    let at = |start: u32| Ask {
        start,
        ..here.ask.clone()
    };
    let mut links = Vec::new();
    if here.ask.start > 0 {
        links.push(here.link(&at(0), "First page"));
    }
    if more {
        let next = at(here.ask.start.saturating_add(page));
        links.push(here.link(&next, "More results"));
    }
    match links.is_empty() {
        true => String::new(),
        false => format!("<p class=\"pages\">{}</p>\n", links.join(" · ")),
    }
}

fn result_row(item: &SearchItem, names: &Names, here: &Here) -> String {
    let title = match item.title.is_empty() {
        true => "a post that isn't shown".to_string(),
        false => escape(&item.title),
    };
    let label = match item.is_comment {
        true => format!("Comment on “{title}”"),
        false => title,
    };
    format!(
        "<li><a class=\"title\" href=\"{}\" dir=\"auto\">{label}</a>\
         <span class=\"snippet\" dir=\"auto\">{}</span>\
         <span class=\"quiet meta\">{} · {}</span></li>\n",
        address(item, here),
        snippet_html(&item.snippet),
        person(&item.author, names),
        ago(item.time, here.now)
    )
}

/// Where the match is: the post, or its comment on the right page of it.
fn address(item: &SearchItem, here: &Here) -> String {
    let post = format!("{}/p/{}", here.base, id_to_hex(&item.post));
    if !item.is_comment {
        return post;
    }
    let comment = id_to_hex(&item.id);
    // A post that isn't shown folds its comments.
    let thread = match item.title.is_empty() {
        true => "&amp;thread=1",
        false => "",
    };
    format!("{post}?at={comment}{thread}#c-{comment}")
}

/// The snippet, with the matched words marked.
fn snippet_html(snippet: &str) -> String {
    escape(snippet)
        .replace(MATCH_START, "<mark>")
        .replace(MATCH_END, "</mark>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_are_kept_short() {
        let long = format!("q={}", "ab+".repeat(500));
        assert_eq!(Ask::read(Some(&long)).text, ["ab"; MAX_WORDS].join(" "));
        let one = format!("q={}", "x".repeat(5000));
        assert_eq!(Ask::read(Some(&one)).text.len(), MAX_CHARS);
        assert_eq!(Ask::read(Some("q=%00+%20")).text, "");
    }
}
