//! Reading a journal for the app: topics, sorted posts, one post and its
//! comments, in pages (SPEC §5). Hidden words come only when asked for.

use journal_core::Id;
use journal_core::display::{Sigil, full_fingerprint, proquint_name, short_fingerprint, sigil};
use journal_core::journal::{ArchiveView, Status, Viewer};
use journal_store::{
    CommentOrder, CommentRow, JournalStore, Page, PostOrder, PostRow, SearchOrder, TopicRow,
};
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::json;
use crate::markdown::to_html_with_mentions;
use crate::mutes::Muted;

/// Posts or comments per page.
pub const PAGE_SIZE: usize = 50;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// How the reader chose to sort (SPEC §5.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    LatestActivity,
    NewestPost,
    MostStars(StarWindow),
    MostComments,
}

/// Which posts "most stars" looks at: those made in this window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StarWindow {
    Week,
    Month,
    AllTime,
}

/// Why words are not shown, and who chose that (SPEC §9.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    #[serde(serialize_with = "json::status")]
    pub status: Status,
    /// The mod or admin who hid or removed it, if known.
    #[serde(serialize_with = "json::optional_id")]
    pub by: Option<Id>,
    /// Their name, like "~lusab-dorif".
    pub by_name: Option<String>,
    #[serde(serialize_with = "json::optional_sigil")]
    pub by_sigil: Option<Sigil>,
    /// The reason code's name, like "spam".
    pub reason: Option<String>,
}

/// A post as listed. The title is empty unless the post is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    #[serde(serialize_with = "json::id")]
    pub topic: Id,
    #[serde(serialize_with = "json::id")]
    pub author: Id,
    /// A name for knowing someone at a glance, like "~lusab-dorif" (SPEC §4.7).
    pub author_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub author_sigil: Sigil,
    pub title: String,
    pub time: u64,
    pub last_activity: u64,
    pub comments: usize,
    pub stars: usize,
    pub pinned: bool,
    pub locked: bool,
    /// Set when the post is not shown.
    pub note: Option<Note>,
}

/// One page of a topic. Pinned posts come only with the first page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostList {
    pub pinned: Vec<PostItem>,
    pub posts: Vec<PostItem>,
    /// True if another page follows.
    pub more: bool,
    /// Where the next page starts. Posts left out still count.
    pub next: usize,
}

/// An open post: its row, and its words if shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PostDetail {
    pub item: PostItem,
    /// The words as written, for quoting and editing.
    pub words: Option<String>,
    /// The words as safe HTML, for showing (SPEC §8).
    pub html: Option<String>,
    /// Who the shown words mention.
    pub mentions: Vec<MentionItem>,
}

/// Someone an entry mentions. `@[n]` in its words is the n-th of these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MentionItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
}

fn mention_items(ids: Vec<Id>) -> Vec<MentionItem> {
    ids.into_iter()
        .map(|id| MentionItem {
            id,
            name: name_of(&id),
            sigil: sigil(&id),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommentItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    #[serde(serialize_with = "json::id")]
    pub author: Id,
    pub author_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub author_sigil: Sigil,
    pub time: u64,
    /// The words, if shown.
    pub words: Option<String>,
    /// The words as safe HTML, if shown.
    pub html: Option<String>,
    /// Comments this one quotes, if shown. Fetch each with `comment`.
    #[serde(serialize_with = "json::ids")]
    pub quotes: Vec<Id>,
    /// Who the shown words mention.
    pub mentions: Vec<MentionItem>,
    pub note: Option<Note>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommentPage {
    pub comments: Vec<CommentItem>,
    pub more: bool,
}

/// Hidden or held words, when the reader asks to see them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Revealed {
    /// Posts have a title; comments don't.
    pub title: Option<String>,
    pub words: String,
    pub html: String,
    /// Comments a comment quotes.
    #[serde(serialize_with = "json::ids")]
    pub quotes: Vec<Id>,
    pub mentions: Vec<MentionItem>,
}

/// A topic as listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TopicItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub title: String,
    pub description: String,
    /// Who may post: "members" or "mods".
    pub post_rights: String,
    pub archived: bool,
    /// Where it goes in the topic list, lowest first.
    pub order: u16,
}

pub fn topics(store: &JournalStore) -> Result<Vec<TopicItem>, DaemonError> {
    let rows = store.index().topic_rows()?;
    Ok(rows.into_iter().map(topic_item).collect())
}

fn topic_item(row: TopicRow) -> TopicItem {
    TopicItem {
        id: row.id,
        title: row.title,
        description: row.description,
        post_rights: row.post_rights,
        archived: row.archived,
        order: row.order,
    }
}

/// Set once the journal is archived: it is read-only (SPEC §7.2).
pub fn archived(store: &JournalStore) -> Option<ArchiveView> {
    store.viewer().archived()
}

/// One page of posts, `start` posts in. `topic` None means every topic.
/// Posts `muted` leaves out are skipped (SPEC §9.5).
pub fn posts(
    store: &JournalStore,
    topic: Option<&Id>,
    sort: Sort,
    start: usize,
    muted: &Muted,
    now: u64,
) -> Result<PostList, DaemonError> {
    let index = store.index();
    let pinned = match start {
        0 => index.pinned_rows(topic)?,
        _ => Vec::new(),
    };
    let pinned = pinned
        .into_iter()
        .filter(|row| !muted.hides_post(&row.id, &row.author))
        .collect();
    let order = order_for(sort, now);
    let mut kept = Vec::new();
    let mut next = start;
    let mut more = true;
    while more && kept.len() < PAGE_SIZE {
        let page = Page {
            skip: next,
            count: PAGE_SIZE + 1,
        };
        let rows = index.post_rows(topic, order, now, page)?;
        more = rows.len() > PAGE_SIZE;
        for row in rows.into_iter().take(PAGE_SIZE) {
            if kept.len() == PAGE_SIZE {
                more = true;
                break;
            }
            next += 1;
            if !muted.hides_post(&row.id, &row.author) {
                kept.push(row);
            }
        }
    }
    Ok(PostList {
        pinned: post_items(store, pinned)?,
        posts: post_items(store, kept)?,
        more,
        next,
    })
}

/// One post, with its words if they are shown.
pub fn post(store: &JournalStore, id: &Id) -> Result<PostDetail, DaemonError> {
    let row = store.index().post_row(id)?.ok_or(DaemonError::NoSuchPost)?;
    let item = post_item(store, row)?;
    let viewer = store.viewer();
    let words = match item.note {
        None => viewer.post(id).map(|post| post.words),
        Some(_) => None,
    };
    let ids = match words {
        Some(_) => viewer.shown_mentions(id),
        None => Vec::new(),
    };
    let html = words
        .as_deref()
        .map(|w| to_html_with_mentions(w, ids.len()));
    Ok(PostDetail {
        item,
        words,
        html,
        mentions: mention_items(ids),
    })
}

/// One page of a post's comments, oldest first, `start` comments in.
pub fn comments(
    store: &JournalStore,
    post: &Id,
    start: usize,
    now: u64,
) -> Result<CommentPage, DaemonError> {
    comments_order(store, post, start, now, CommentOrder::OldestFirst)
}

pub fn comments_order(
    store: &JournalStore,
    post: &Id,
    start: usize,
    now: u64,
    order: CommentOrder,
) -> Result<CommentPage, DaemonError> {
    let page = Page {
        skip: start,
        count: PAGE_SIZE + 1,
    };
    let mut rows = store.index().comment_rows_order(post, now, page, order)?;
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let viewer = store.viewer();
    let mut comments = Vec::new();
    for row in rows {
        comments.push(comment_item(store, &viewer, row)?);
    }
    Ok(CommentPage { comments, more })
}

/// Where the page of comments holding this one starts, if it is on `post`.
pub fn comment_page_start(
    store: &JournalStore,
    post: &Id,
    comment: &Id,
    now: u64,
) -> Result<Option<usize>, DaemonError> {
    let place = store.index().comment_place(post, comment, now)?;
    Ok(place.map(|n| n - n % PAGE_SIZE))
}

/// One comment, such as one being quoted. None if it isn't a comment.
pub fn comment(store: &JournalStore, id: &Id) -> Result<Option<CommentItem>, DaemonError> {
    let viewer = store.viewer();
    match viewer.comment(id) {
        Some(found) => {
            let row = CommentRow {
                id: found.id,
                post: found.post,
                author: found.author,
                time: found.time,
                status: found.status,
            };
            Ok(Some(comment_item(store, &viewer, row)?))
        }
        None => Ok(None),
    }
}

/// The words of a hidden or held post or comment: one click away
/// (SPEC §9.5). Removed and deleted words are gone, so None.
pub fn reveal(store: &JournalStore, id: &Id) -> Option<Revealed> {
    let viewer = store.viewer();
    let ids = viewer.shown_mentions(id);
    if let Some(post) = viewer.post(id) {
        return can_reveal(post.status).then(|| Revealed {
            title: Some(post.title),
            html: to_html_with_mentions(&post.words, ids.len()),
            words: post.words,
            quotes: Vec::new(),
            mentions: mention_items(ids),
        });
    }
    let comment = viewer.comment(id)?;
    can_reveal(comment.status).then(|| Revealed {
        title: None,
        html: to_html_with_mentions(&comment.words, ids.len()),
        words: comment.words,
        quotes: comment.quotes,
        mentions: mention_items(ids),
    })
}

fn can_reveal(status: Status) -> bool {
    matches!(status, Status::Hidden | Status::Held)
}

fn order_for(sort: Sort, now: u64) -> PostOrder {
    match sort {
        Sort::LatestActivity => PostOrder::LatestActivity,
        Sort::NewestPost => PostOrder::Newest,
        Sort::MostComments => PostOrder::MostComments,
        Sort::MostStars(window) => PostOrder::MostStars {
            since: window_start(window, now),
        },
    }
}

fn window_start(window: StarWindow, now: u64) -> u64 {
    match window {
        StarWindow::Week => now.saturating_sub(7 * DAY_MS),
        StarWindow::Month => now.saturating_sub(30 * DAY_MS),
        StarWindow::AllTime => 0,
    }
}

fn post_items(store: &JournalStore, rows: Vec<PostRow>) -> Result<Vec<PostItem>, DaemonError> {
    let mut items = Vec::new();
    for row in rows {
        items.push(post_item(store, row)?);
    }
    Ok(items)
}

fn post_item(store: &JournalStore, row: PostRow) -> Result<PostItem, DaemonError> {
    let note = note_for(store, &row.id, row.status)?;
    let title = match note {
        None => row.title,
        Some(_) => String::new(),
    };
    Ok(PostItem {
        id: row.id,
        topic: row.topic,
        author: row.author,
        author_name: name_of(&row.author),
        author_sigil: sigil(&row.author),
        title,
        time: row.time,
        last_activity: row.last_activity,
        comments: row.comments,
        stars: row.stars,
        pinned: row.pin.is_some(),
        locked: row.locked,
        note,
    })
}

/// A comment's row, with its words and quotes only if it is shown.
fn comment_item(
    store: &JournalStore,
    viewer: &Viewer<'_>,
    row: CommentRow,
) -> Result<CommentItem, DaemonError> {
    let note = note_for(store, &row.id, row.status)?;
    let shown = match note {
        None => viewer.comment(&row.id),
        Some(_) => None,
    };
    let (words, quotes, ids) = match shown {
        Some(view) => (
            Some(view.words),
            view.quotes,
            viewer.shown_mentions(&row.id),
        ),
        None => (None, Vec::new(), Vec::new()),
    };
    Ok(CommentItem {
        id: row.id,
        author: row.author,
        author_name: name_of(&row.author),
        author_sigil: sigil(&row.author),
        time: row.time,
        html: words
            .as_deref()
            .map(|w| to_html_with_mentions(w, ids.len())),
        words,
        quotes,
        mentions: mention_items(ids),
        note,
    })
}

/// You, as this journal sees you: what the app may offer you.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct You {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    pub member: bool,
    /// "admin", "mod", or None for a plain member.
    pub role: Option<&'static str>,
    /// False once the journal is archived: nobody writes then (SPEC §7.2).
    pub can_write: bool,
    /// Only members can read this journal; its forks must be private too.
    pub journal_private: bool,
}

pub fn you(store: &JournalStore, me: &Id) -> You {
    let viewer = store.viewer();
    let found = viewer.members().into_iter().find(|m| m.identity == *me);
    You {
        id: *me,
        name: name_of(me),
        sigil: sigil(me),
        member: found.is_some(),
        role: found.and_then(|m| m.role).map(|role| role.name()),
        can_write: viewer.archived().is_none(),
        journal_private: store.is_private(),
    }
}

/// Someone, as their page shows them (SPEC §4.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PersonInfo {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    /// Like "1ba9-c263-09fd-6586".
    pub short_fingerprint: String,
    /// All 64 hex digits, for when trust matters.
    pub full_fingerprint: String,
    pub member: bool,
    pub role: Option<&'static str>,
    pub probation: bool,
    /// On probation: posts that count so far, and how many they need.
    pub counted_posts: usize,
    pub bar: u16,
}

pub fn person(store: &JournalStore, id: &Id) -> PersonInfo {
    let found = store
        .viewer()
        .members()
        .into_iter()
        .find(|m| m.identity == *id);
    PersonInfo {
        id: *id,
        name: name_of(id),
        sigil: sigil(id),
        short_fingerprint: short_fingerprint(id),
        full_fingerprint: full_fingerprint(id),
        member: found.is_some(),
        role: found.as_ref().and_then(|m| m.role).map(|role| role.name()),
        probation: found.as_ref().is_some_and(|m| m.probation),
        counted_posts: found.as_ref().map_or(0, |m| m.counted_posts),
        bar: found.as_ref().map_or(0, |m| m.bar),
    }
}

/// One page of someone's posts in this journal, newest first. Pinned
/// posts are in with the rest.
pub fn posts_by(
    store: &JournalStore,
    author: &Id,
    start: usize,
    now: u64,
) -> Result<PostList, DaemonError> {
    let page = Page {
        skip: start,
        count: PAGE_SIZE + 1,
    };
    let mut rows = store.index().author_post_rows(author, now, page)?;
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next = start + rows.len();
    Ok(PostList {
        pinned: Vec::new(),
        posts: post_items(store, rows)?,
        more,
        next,
    })
}

/// Who a comment replies to: the post's author and the authors of what
/// it quotes, once each, never you. They get a petname (SPEC §5.4).
pub fn replied_to(store: &JournalStore, post: &Id, quotes: &[Id], me: &Id) -> Vec<Id> {
    let viewer = store.viewer();
    let author_of = |id: &Id| match viewer.post(id) {
        Some(found) => Some(found.author),
        None => viewer.comment(id).map(|found| found.author),
    };
    let mut people = Vec::new();
    for person in std::iter::once(post).chain(quotes).filter_map(author_of) {
        if person != *me && !people.contains(&person) {
            people.push(person);
        }
    }
    people
}

/// A member as the fork wizard lists them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemberItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    pub role: Option<&'static str>,
}

/// Everyone in the journal now, admins and mods first.
pub fn members(store: &JournalStore) -> Vec<MemberItem> {
    let mut found: Vec<MemberItem> = store
        .viewer()
        .members()
        .into_iter()
        .map(|m| MemberItem {
            id: m.identity,
            name: name_of(&m.identity),
            sigil: sigil(&m.identity),
            role: m.role.map(|role| role.name()),
        })
        .collect();
    found.sort_by_key(|m| (m.role.is_none(), m.role != Some("admin")));
    found
}

/// One search match: a post, or a comment and the post it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchItem {
    /// The post or comment that matched.
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    /// The post to open: itself, or the one the comment is on.
    #[serde(serialize_with = "json::id")]
    pub post: Id,
    #[serde(serialize_with = "json::id")]
    pub topic: Id,
    pub is_comment: bool,
    /// The post's title.
    pub title: String,
    #[serde(serialize_with = "json::id")]
    pub author: Id,
    pub author_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub author_sigil: Sigil,
    pub time: u64,
    /// Words around the match. Matches sit between U+0002 and U+0003, so
    /// the page can mark them without any HTML.
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchPage {
    pub results: Vec<SearchItem>,
    pub more: bool,
}

/// Shown posts and comments holding every word of `text`, `start` results
/// in (SPEC §2). The last word may be unfinished.
pub fn search(
    store: &JournalStore,
    text: &str,
    order: SearchOrder,
    start: usize,
    now: u64,
) -> Result<SearchPage, DaemonError> {
    let page = Page {
        skip: start,
        count: PAGE_SIZE + 1,
    };
    let mut rows = store.index().search_rows(text, order, now, page)?;
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let viewer = store.viewer();
    let mut results = Vec::new();
    for row in rows {
        let (post_id, author, time, is_comment) = match viewer.comment(&row.id) {
            Some(found) => (found.post, found.author, found.time, true),
            None => match viewer.post(&row.id) {
                Some(found) => (found.id, found.author, found.time, false),
                None => continue,
            },
        };
        let Some(post) = viewer.post(&post_id) else {
            continue;
        };
        // A shown comment can sit on a hidden post: keep its title out.
        let title = match post.status {
            Status::Shown => post.title,
            _ => String::new(),
        };
        results.push(SearchItem {
            id: row.id,
            post: post_id,
            topic: post.topic,
            is_comment,
            title,
            author,
            author_name: name_of(&author),
            author_sigil: sigil(&author),
            time,
            snippet: row.snippet,
        });
    }
    Ok(SearchPage { results, more })
}

/// Did you star this post?
pub fn starred(store: &JournalStore, post: &Id, me: &Id) -> bool {
    store.viewer().starred(post, me)
}

/// Which of these posts you starred, in the same order. One look for a
/// whole page of posts.
pub fn starred_among(store: &JournalStore, posts: &[Id], me: &Id) -> Vec<bool> {
    let viewer = store.viewer();
    posts.iter().map(|post| viewer.starred(post, me)).collect()
}

/// "~lusab-dorif": the CLI shows the same name.
pub fn name_of(id: &Id) -> String {
    format!("~{}", proquint_name(id))
}

/// None when shown. Hides and prunes say who did it and why.
fn note_for(store: &JournalStore, id: &Id, status: Status) -> Result<Option<Note>, DaemonError> {
    let action = match status {
        Status::Shown => return Ok(None),
        Status::Hidden => Some("mod.hide"),
        Status::Pruned => Some("mod.prune"),
        Status::Held | Status::Deleted => None,
    };
    let found = match action {
        Some(action) => store.index().latest_mod_action(id, action)?,
        None => None,
    };
    let (by, reason) = match found {
        Some((who, reason)) => (Some(who), reason),
        None => (None, None),
    };
    let by_name = by.as_ref().map(name_of);
    let by_sigil = by.as_ref().map(sigil);
    Ok(Some(Note {
        status,
        by,
        by_name,
        by_sigil,
        reason,
    }))
}
