//! A journal's page, and one topic's: the topics, then a list of posts.

use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::response::Response;
use journal_core::Id;
use journal_core::journal::Status;
use journal_daemon::DaemonError;
use journal_daemon::hex::{id_from_hex, id_to_hex};
use journal_daemon::mutes::Muted;
use journal_daemon::read::{self, Note, PostItem, PostList, TopicItem};
use journal_daemon::sign::now_ms;
use journal_store::JournalStore;

use super::{Site, missing, page, read_journal, trouble};
use crate::html::escape;
use crate::listing::{Listing, SORTS};
use crate::shown::Shown;
use crate::time::ago;

/// What these pages show, read from the journal in one go.
struct Contents {
    topics: Vec<TopicItem>,
    posts: PostList,
    archived: bool,
}

pub async fn journal_page(
    State(site): State<Arc<Site>>,
    Path(journal): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    posts_page(&site, &journal, None, query).await
}

pub async fn topic_page(
    State(site): State<Arc<Site>>,
    Path((journal, topic)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    match id_from_hex(&topic) {
        Some(topic) => posts_page(&site, &journal, Some(topic), query).await,
        None => missing(&site),
    }
}

async fn posts_page(
    site: &Site,
    journal: &str,
    topic: Option<Id>,
    query: Option<String>,
) -> Response {
    let Some(journal) = site.journal(journal) else {
        return missing(site);
    };
    let listing = Listing::read(query.as_deref());
    let now = now_ms();
    let read = read_journal(journal, move |store| contents(store, topic, listing, now)).await;
    let Ok(contents) = read else {
        return trouble(site);
    };
    let open = contents.topics.iter().find(|t| Some(t.id) == topic);
    if topic.is_some() && open.is_none() {
        return missing(site);
    }
    let title = open.map_or(&journal.name, |t| &t.title);
    let here = Here {
        base: format!("{}/j/{}", site.path, id_to_hex(&journal.id)),
        topic,
        listing,
        now,
    };
    let main = format!(
        "{}{}{}",
        head(journal, &contents, &here),
        topic_list(&contents.topics, &here),
        post_list(&contents, open, &here)
    );
    page(site, title, &main)
}

fn contents(
    store: &JournalStore,
    topic: Option<Id>,
    listing: Listing,
    now: u64,
) -> Result<Contents, DaemonError> {
    let start = usize::try_from(listing.start).unwrap_or(usize::MAX);
    let nobody = Muted::default();
    Ok(Contents {
        topics: read::topics(store)?,
        posts: read::posts(store, topic.as_ref(), listing.sort, start, &nobody, now)?,
        archived: read::archived(store).is_some(),
    })
}

/// Where the reader is, for making links.
struct Here {
    /// The journal's own address.
    base: String,
    topic: Option<Id>,
    listing: Listing,
    now: u64,
}

impl Here {
    /// This same page with another listing, as safe HTML.
    fn link(&self, listing: Listing, words: &str) -> String {
        let topic = match &self.topic {
            Some(topic) => format!("/t/{}", id_to_hex(topic)),
            None => String::new(),
        };
        format!(
            "<a href=\"{}{topic}{}\">{words}</a>",
            self.base,
            escape(&listing.query())
        )
    }
}

fn head(journal: &Shown, contents: &Contents, here: &Here) -> String {
    let note = match contents.archived {
        true => "<p class=\"quiet\">This journal is archived: it is read-only.</p>",
        false => "",
    };
    format!(
        "<h1 dir=\"auto\"><a href=\"{}\">{}</a></h1>\n<p dir=\"auto\">{}</p>\n{note}\n",
        here.base,
        escape(&journal.name),
        escape(&journal.description)
    )
}

fn topic_list(topics: &[TopicItem], here: &Here) -> String {
    let mut list = String::from("<nav><ul class=\"topics\">\n");
    list.push_str(&topic_link(
        &here.base,
        "All posts",
        here.topic.is_none(),
        "",
    ));
    for topic in topics {
        let address = format!("{}/t/{}", here.base, id_to_hex(&topic.id));
        let tag = if topic.archived { " (archived)" } else { "" };
        let open = here.topic == Some(topic.id);
        list.push_str(&topic_link(&address, &escape(&topic.title), open, tag));
    }
    list.push_str("</ul></nav>\n");
    list
}

/// `words` is already safe HTML.
fn topic_link(address: &str, words: &str, open: bool, tag: &str) -> String {
    let current = if open { " aria-current=\"page\"" } else { "" };
    format!("<li dir=\"auto\"><a href=\"{address}\"{current}>{words}</a>{tag}</li>\n")
}

fn post_list(contents: &Contents, open: Option<&TopicItem>, here: &Here) -> String {
    let mut out = String::new();
    if let Some(topic) = open {
        out.push_str(&format!(
            "<h2 dir=\"auto\">{}</h2>\n<p class=\"quiet\" dir=\"auto\">{}</p>\n",
            escape(&topic.title),
            escape(&topic.description)
        ));
    }
    out.push_str(&sort_links(here));
    let posts = &contents.posts;
    if posts.pinned.is_empty() && posts.posts.is_empty() {
        out.push_str("<p class=\"quiet\">No posts here.</p>\n");
    } else {
        out.push_str("<ul class=\"posts\">\n");
        for item in posts.pinned.iter().chain(&posts.posts) {
            out.push_str(&post_row(item, here.now));
        }
        out.push_str("</ul>\n");
    }
    out.push_str(&page_links(posts, here));
    out
}

fn sort_links(here: &Here) -> String {
    let mut links = Vec::new();
    for (sort, _, words) in SORTS {
        let link = match sort == here.listing.sort {
            true => format!("<b>{words}</b>"),
            false => here.link(Listing { sort, start: 0 }, words),
        };
        links.push(link);
    }
    format!("<p class=\"quiet sorts\">Sort: {}</p>\n", links.join(" · "))
}

fn page_links(posts: &PostList, here: &Here) -> String {
    let sort = here.listing.sort;
    let mut links = Vec::new();
    if here.listing.start > 0 {
        links.push(here.link(Listing { sort, start: 0 }, "First page"));
    }
    if let (true, Ok(start)) = (posts.more, u32::try_from(posts.next)) {
        links.push(here.link(Listing { sort, start }, "More posts"));
    }
    match links.is_empty() {
        true => String::new(),
        false => format!("<p class=\"pages\">{}</p>\n", links.join(" · ")),
    }
}

fn post_row(item: &PostItem, now: u64) -> String {
    let title = match &item.note {
        None => format!(
            "<span class=\"title\" dir=\"auto\">{}</span>",
            escape(&item.title)
        ),
        Some(note) => format!("<span class=\"quiet\">{}</span>", escape(&note_text(note))),
    };
    let mut parts = Vec::new();
    if item.pinned {
        parts.push("Pinned".to_string());
    }
    parts.push(escape(&item.author_name));
    parts.push(ago(item.time, now));
    match item.comments {
        0 => {}
        1 => parts.push("1 comment".to_string()),
        n => parts.push(format!("{n} comments")),
    }
    if item.stars > 0 {
        parts.push(format!("★ {}", item.stars));
    }
    if item.locked {
        parts.push("Locked".to_string());
    }
    format!(
        "<li>{title}<span class=\"quiet meta\">{}</span></li>\n",
        parts.join(" · ")
    )
}

/// What shows in place of words that aren't shown (SPEC §9.5).
fn note_text(note: &Note) -> String {
    let by = match &note.by_name {
        Some(name) => format!(" by {name}"),
        None => String::new(),
    };
    let why = match &note.reason {
        Some(reason) => format!(" · {}", reason.replace('_', " ")),
        None => String::new(),
    };
    match note.status {
        Status::Hidden => format!("Hidden{by}{why}"),
        Status::Pruned => format!("Removed{by}{why}"),
        Status::Held => "Waiting for a mod".to_string(),
        Status::Deleted => "Deleted by its author".to_string(),
        Status::Shown => "Not shown".to_string(),
    }
}
