//! One post: its words, then its comments, oldest first.

use std::sync::Arc;

use axum::extract::{Path, RawQuery, State};
use axum::response::Response;
use journal_core::Id;
use journal_core::journal::Status;
use journal_daemon::DaemonError;
use journal_daemon::hex::{id_from_hex, id_to_hex};
use journal_daemon::markdown::to_web_html;
use journal_daemon::read::{self, CommentItem, MentionItem, Note, PAGE_SIZE, PostDetail};
use journal_daemon::sign::now_ms;
use journal_store::JournalStore;

use super::parts::{comment_count, fill_mentions, note_html, person, post_meta};
use super::{Site, journal_head, missing, not_listed, page, read_journal, trouble};
use crate::html::escape;
use crate::names::Names;
use crate::settings::Writing;
use crate::time::ago;

/// A quote shows this much; the rest is at the comment itself. Without
/// this, quotes of long comments could make a page huge.
const QUOTE_CHARS: usize = 300;

/// How the post is asked for: `?start=50&show=<id>&thread=1`, or
/// `?at=<comment>` for the page that comment is on.
#[derive(Debug, Clone, Copy, Default)]
struct Ask {
    /// How many comments to skip.
    start: u32,
    /// A comment whose page to show, in place of `start`.
    at: Option<Id>,
    /// Hidden words to show anyway.
    show: Option<Id>,
    /// Show the comments, even of a post that isn't shown.
    thread: bool,
    /// Just starred from this browser: show "★ Starred · Unstar".
    starred: bool,
}

impl Ask {
    fn read(query: Option<&str>) -> Ask {
        let mut ask = Ask::default();
        for pair in query.unwrap_or("").split('&') {
            match pair.split_once('=') {
                Some(("start", number)) => ask.start = number.parse().unwrap_or(0),
                Some(("at", id)) => ask.at = id_from_hex(id),
                Some(("show", id)) => ask.show = id_from_hex(id),
                Some(("thread", value)) => ask.thread = value == "1",
                Some(("starred", value)) => ask.starred = value == "1",
                _ => {}
            }
        }
        ask
    }

    /// As a query in safe HTML.
    fn query(&self) -> String {
        let mut query = format!("?start={}", self.start);
        if let Some(id) = &self.show {
            query.push_str(&format!("&amp;show={}", id_to_hex(id)));
        }
        if self.thread {
            query.push_str("&amp;thread=1");
        }
        query
    }
}

/// Words to show, as safe HTML except for the mentions in it.
struct Words {
    html: String,
    mentions: Vec<MentionItem>,
}

/// A comment as shown: its words, or why not, and what it quotes.
struct Comment {
    item: CommentItem,
    words: Option<Words>,
    quotes: Vec<Quote>,
}

struct Quote {
    author: Option<Id>,
    /// Empty if the note is set, or if there is no such comment.
    start: String,
    note: Option<Note>,
}

/// What the page shows, read from the journal in one go.
struct Contents {
    /// What was asked, with the right page worked out.
    ask: Ask,
    post: PostDetail,
    title: String,
    words: Option<Words>,
    topic: String,
    comments: Vec<Comment>,
    more: bool,
    /// The comments are left out until asked for.
    folded: bool,
    archived: bool,
    names: Names,
}

pub async fn post_page(
    State(site): State<Arc<Site>>,
    Path((journal, post)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    let (Some(journal), Some(id)) = (site.journal(&journal), id_from_hex(&post)) else {
        return missing(&site);
    };
    let journal = &journal;
    let asked = Ask::read(query.as_deref());
    let now = now_ms();
    let cache = journal.names.clone();
    let read = read_journal(&site, journal, move |local| {
        contents(&local.store, &id, asked, cache.get(local), now)
    });
    let contents = match read.await {
        Ok(contents) => contents,
        Err(DaemonError::NoSuchPost) => return missing(&site),
        Err(_) => return trouble(&site),
    };
    let here = Here {
        base: format!("{}/j/{}", site.path, id_to_hex(&journal.id)),
        post: id,
        ask: contents.ask,
        now,
        writes: site.writing != Writing::Off && !contents.archived,
    };
    let ask = contents.ask;
    let main = format!(
        "{}{}{}",
        journal_head(&site, journal, contents.archived, ""),
        post_html(&contents, &here),
        comments_html(&contents, &here)
    );
    let response = page(&site, &contents.title, &main);
    match ask.show.is_some() || ask.starred {
        true => not_listed(response),
        false => response,
    }
}

fn contents(
    store: &JournalStore,
    id: &Id,
    ask: Ask,
    names: Names,
    now: u64,
) -> Result<Contents, DaemonError> {
    let post = read::post(store, id)?;
    let ask = at_its_page(store, id, ask, now)?;
    let topics = read::topics(store)?;
    let topic = topics.into_iter().find(|t| t.id == post.item.topic);
    let revealed = reveal(store, id, post.item.note.as_ref(), ask);
    let title = match (&post.item.note, &revealed) {
        (None, _) => post.item.title.clone(),
        (_, Some(shown)) => shown.title.clone().unwrap_or_default(),
        (Some(_), None) => "A post that isn't shown".to_string(),
    };
    let words = words(post.words.as_deref(), &post.mentions, revealed);
    // A thread goes with its post (SPEC §9.5).
    let folded = post.item.note.is_some() && !ask.thread;
    let (comments, more) = match folded {
        true => (Vec::new(), false),
        false => comments(store, id, ask, now)?,
    };
    Ok(Contents {
        ask,
        title,
        words,
        topic: topic.map(|t| t.title).unwrap_or_default(),
        comments,
        more,
        folded,
        archived: read::archived(store).is_some(),
        names,
        post,
    })
}

/// The same, starting at the page the asked-for comment is on.
fn at_its_page(store: &JournalStore, post: &Id, ask: Ask, now: u64) -> Result<Ask, DaemonError> {
    let Some(comment) = ask.at else {
        return Ok(ask);
    };
    let start = read::comment_page_start(store, post, &comment, now)?.unwrap_or(0);
    Ok(Ask {
        start: u32::try_from(start).unwrap_or(0),
        at: None,
        ..ask
    })
}

fn comments(
    store: &JournalStore,
    post: &Id,
    ask: Ask,
    now: u64,
) -> Result<(Vec<Comment>, bool), DaemonError> {
    let start = usize::try_from(ask.start).unwrap_or(usize::MAX);
    let found = read::comments(store, post, start, now)?;
    let mut comments = Vec::new();
    for item in found.comments {
        let revealed = reveal(store, &item.id, item.note.as_ref(), ask);
        let quoted = match &revealed {
            Some(shown) => &shown.quotes,
            None => &item.quotes,
        };
        let mut quotes = Vec::new();
        for id in quoted {
            quotes.push(quote(store, id)?);
        }
        comments.push(Comment {
            words: words(item.words.as_deref(), &item.mentions, revealed),
            quotes,
            item,
        });
    }
    Ok((comments, found.more))
}

/// Hidden words, if asked for. Held ones never show on the web (SPEC §3).
fn reveal(store: &JournalStore, id: &Id, note: Option<&Note>, ask: Ask) -> Option<read::Revealed> {
    let hidden = note.is_some_and(|n| n.status == Status::Hidden);
    match hidden && ask.show == Some(*id) {
        true => read::reveal(store, id),
        false => None,
    }
}

fn words(
    shown: Option<&str>,
    mentions: &[MentionItem],
    revealed: Option<read::Revealed>,
) -> Option<Words> {
    if let Some(found) = revealed {
        return Some(Words {
            html: to_web_html(&found.words, found.mentions.len()),
            mentions: found.mentions,
        });
    }
    Some(Words {
        html: to_web_html(shown?, mentions.len()),
        mentions: mentions.to_vec(),
    })
}

/// The start of a quoted comment or post, as plain text.
fn quote(store: &JournalStore, id: &Id) -> Result<Quote, DaemonError> {
    let (author, words, mentions, note) = match read::comment(store, id)? {
        Some(found) => (found.author, found.words, found.mentions, found.note),
        None => match read::post(store, id) {
            Ok(found) => (
                found.item.author,
                found.words,
                found.mentions,
                found.item.note,
            ),
            Err(DaemonError::NoSuchPost) => {
                return Ok(Quote {
                    author: None,
                    start: String::new(),
                    note: None,
                });
            }
            Err(error) => return Err(error),
        },
    };
    Ok(Quote {
        author: Some(author),
        start: quote_start(&words.unwrap_or_default(), &mentions),
        note,
    })
}

fn quote_start(words: &str, mentions: &[MentionItem]) -> String {
    let mut start: String = words.chars().take(QUOTE_CHARS).collect();
    if start.len() < words.len() {
        start.push('…');
    }
    for (at, mention) in mentions.iter().enumerate() {
        start = start.replace(&format!("@[{}]", at + 1), &format!("@{}", mention.name));
    }
    start
}

/// Where the reader is, for making links.
struct Here {
    /// The journal's own address.
    base: String,
    post: Id,
    ask: Ask,
    now: u64,
    /// Writing is on here, so star, comment, and "…" show.
    writes: bool,
}

impl Here {
    /// This same post, asked for another way.
    fn link(&self, ask: Ask, words: &str) -> String {
        format!(
            "<a href=\"{}/p/{}{}\" rel=\"nofollow\">{words}</a>",
            self.base,
            id_to_hex(&self.post),
            ask.query()
        )
    }

    /// A link to the write page. It runs the script; this page doesn't.
    fn write(&self, what: &str, id: &Id, words: &str) -> String {
        format!(
            "<a href=\"{}/write?{what}={}\" rel=\"nofollow\">{words}</a>",
            self.base,
            id_to_hex(id)
        )
    }

    /// "…": the app's menu, on the write page.
    fn more(&self, id: &Id) -> String {
        format!(
            "<a class=\"more\" href=\"{}/write?entry={}\" rel=\"nofollow\" title=\"More\" aria-label=\"More\">…</a>",
            self.base,
            id_to_hex(id)
        )
    }
}

/// Under a post, as in the app: star, comment, "…".
fn post_actions(item: &read::PostItem, here: &Here) -> String {
    if !here.writes {
        return String::new();
    }
    let mut links = Vec::new();
    let deleted = item
        .note
        .as_ref()
        .is_some_and(|n| n.status == Status::Deleted);
    // The page can't tell who is looking, only that they just starred it.
    if !deleted && here.ask.starred {
        links.push("<span class=\"starred\">★ Starred</span>".to_string());
        links.push(here.write("unstar", &item.id, "Unstar"));
    } else if !deleted {
        links.push(here.write("star", &item.id, "☆ Star"));
    }
    links.push(here.write("post", &item.id, "Comment"));
    if !deleted {
        links.push(here.more(&item.id));
    }
    format!("<p class=\"actions\">{}</p>\n", links.join(" · "))
}

fn post_html(contents: &Contents, here: &Here) -> String {
    let item = &contents.post.item;
    let title = match (&item.note, &contents.words) {
        (Some(note), None) => note_html(note, &contents.names),
        _ => escape(&contents.title),
    };
    format!(
        "<p><a href=\"{}/t/{}\" dir=\"auto\">{}</a></p>\n\
         <article><h2 dir=\"auto\">{title}</h2>\n{}\n{}{}</article>\n",
        here.base,
        id_to_hex(&item.topic),
        escape(&contents.topic),
        post_meta(item, &contents.names, here.now),
        words_html(
            &item.id,
            item.note.as_ref(),
            contents.words.as_ref(),
            &contents.names,
            here
        ),
        post_actions(item, here)
    )
}

/// The words; or the note in their place, and a way to see them anyway.
fn words_html(
    id: &Id,
    note: Option<&Note>,
    words: Option<&Words>,
    names: &Names,
    here: &Here,
) -> String {
    let mut out = String::new();
    if let Some(note) = note {
        out.push_str(&format!("<p class=\"quiet\">{}", note_html(note, names)));
        if note.status == Status::Hidden && words.is_none() {
            let ask = Ask {
                show: Some(*id),
                ..here.ask
            };
            out.push_str(&format!(" · {}", here.link(ask, "Show anyway")));
        }
        out.push_str("</p>\n");
    }
    if let Some(words) = words {
        let html = fill_mentions(&words.html, &words.mentions, names);
        out.push_str(&format!("<div class=\"words\" dir=\"auto\">{html}</div>\n"));
    }
    out
}

fn comments_html(contents: &Contents, here: &Here) -> String {
    let count = contents.post.item.comments;
    if contents.folded {
        if count == 0 {
            return String::new();
        }
        let ask = Ask {
            thread: true,
            ..here.ask
        };
        let words = format!("Show {}", comment_count(count));
        return format!("<p>{}</p>\n", here.link(ask, &words));
    }
    let mut out = String::from("<ol class=\"comments\">\n");
    for comment in &contents.comments {
        out.push_str(&comment_html(comment, &contents.names, here));
    }
    out.push_str("</ol>\n");
    out.push_str(&page_links(contents.more, here));
    out
}

fn comment_html(comment: &Comment, names: &Names, here: &Here) -> String {
    let item = &comment.item;
    let mut quotes = String::new();
    for quote in &comment.quotes {
        quotes.push_str(&quote_html(quote, names));
    }
    let deleted = item
        .note
        .as_ref()
        .is_some_and(|n| n.status == Status::Deleted);
    let more = match here.writes && !deleted {
        true => format!(" · {}", here.more(&item.id)),
        false => String::new(),
    };
    format!(
        "<li id=\"c-{}\"><span class=\"quiet meta\">{} · {}{more}</span>\n{quotes}{}</li>\n",
        id_to_hex(&item.id),
        person(&item.author, names),
        ago(item.time, here.now),
        words_html(
            &item.id,
            item.note.as_ref(),
            comment.words.as_ref(),
            names,
            here
        )
    )
}

fn quote_html(quote: &Quote, names: &Names) -> String {
    let inside = match (&quote.note, &quote.author) {
        (Some(note), _) => note_html(note, names),
        (None, None) => "[not found]".to_string(),
        (None, Some(author)) => format!(
            "{} wrote<p dir=\"auto\">{}</p>",
            person(author, names),
            escape(&quote.start)
        ),
    };
    format!("<blockquote class=\"quiet\">{inside}</blockquote>\n")
}

fn page_links(more: bool, here: &Here) -> String {
    let page = u32::try_from(PAGE_SIZE).unwrap_or(u32::MAX);
    let at = |start: u32| Ask {
        start,
        show: None,
        ..here.ask
    };
    let mut links = Vec::new();
    if here.ask.start > 0 {
        links.push(here.link(at(0), "First page"));
    }
    if more {
        links.push(here.link(at(here.ask.start.saturating_add(page)), "More comments"));
    }
    match links.is_empty() {
        true => String::new(),
        false => format!("<p class=\"pages\">{}</p>\n", links.join(" · ")),
    }
}
