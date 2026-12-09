//! The calls the page can make. Each one is listed in build.rs and in
//! capabilities/main.json; nothing else is reachable from the page.
//! IDs come in and go out as hex. Errors go out as short plain text.

use journal_core::Id;
use journal_core::display::{Sigil, sigil};
use journal_daemon::hex::{digest_hex, id_from_hex, id_to_hex};
use journal_daemon::mutes::Muted;
use journal_daemon::notices;
use journal_daemon::read::{
    self, CommentItem, CommentPage, PostDetail, PostItem, PostList, Revealed, SearchPage, Sort,
    TopicItem, You,
};
use journal_daemon::settings;
use journal_daemon::sign::now_ms;
use journal_daemon::{journals, json, put_away};
use journal_store::SearchOrder;
use journal_sync::net::Shared;
use journal_sync::peers::KnownPeers;
use journal_sync::session::Local;
use serde::Serialize;
use tauri::State;

use crate::state::{AppState, Opened};

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct JournalEntry {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
}

/// A topic, and whether you left its drawer open or closed.
#[derive(Serialize)]
pub struct TopicOut {
    #[serde(flatten)]
    pub topic: TopicItem,
    pub open: Option<bool>,
}

/// A post as listed, with its unread dot and drawer choice.
#[derive(Serialize)]
pub struct PostOut {
    #[serde(flatten)]
    pub post: PostItem,
    pub unread: bool,
    pub open: Option<bool>,
    /// You starred it.
    pub starred: bool,
    /// You watch it for new comments.
    pub watched: bool,
}

#[derive(Serialize)]
pub struct PostListOut {
    pub pinned: Vec<PostOut>,
    pub posts: Vec<PostOut>,
    pub more: bool,
    /// Where the next page starts.
    pub next: usize,
}

/// A journal in the picker.
#[derive(Serialize)]
pub struct JournalItem {
    #[serde(flatten)]
    pub journal: JournalEntry,
    /// The one you had open last time.
    pub last: bool,
    /// Notices you haven't seen there.
    pub unseen: usize,
    /// Read-only for good; shown as "<name> (Archived)" (SPEC §7.2).
    pub archived: bool,
}

/// Every journal here, by name, with what's new in each.
#[tauri::command]
pub async fn journals(state: State<'_, AppState>) -> Reply<Vec<JournalItem>> {
    state.wait_ready().await;
    let found = put_away::shown(&state.home).map_err(text)?;
    let last = last_journal(&state);
    Ok(found
        .into_iter()
        .map(|j| JournalItem {
            unseen: unseen_in(&state, &j.id),
            archived: archived_in(&state, &j.id),
            last: last == Some(j.id),
            journal: JournalEntry {
                id: id_to_hex(&j.id),
                sigil: sigil(&j.id),
                name: j.name,
            },
        })
        .collect())
}

/// How many notices you haven't seen in this journal. Zero if it isn't
/// served (it wouldn't open) or you have no identity there.
fn unseen_in(state: &AppState, id: &Id) -> usize {
    let Some(local) = state.server().as_ref().and_then(|s| s.journal(id)) else {
        return 0;
    };
    let folder = journals::folder_for(&state.home, id);
    let Ok(mine) = settings::load(&folder, now_ms()) else {
        return 0;
    };
    let Ok(local) = local.lock() else {
        return 0;
    };
    let Some(me) = local.me.as_ref() else {
        return 0;
    };
    let watched = mine.watched();
    let muted = Muted {
        people: state.mutes().people(),
        posts: mine.hidden(),
    };
    notices::notices(
        &local.store,
        &me.identity,
        &watched,
        mine.notify,
        &muted,
        now_ms(),
    )
    .iter()
    .filter(|notice| !mine.is_seen(&notice.id, notice.time))
    .count()
}

/// Is this journal archived? False if it isn't served.
fn archived_in(state: &AppState, id: &Id) -> bool {
    let Some(local) = state.server().as_ref().and_then(|s| s.journal(id)) else {
        return false;
    };
    local
        .lock()
        .is_ok_and(|local| local.store.viewer().archived().is_some())
}

const LAST_FILE: &str = "last-journal";

/// The journal you had open last, from a small file in your home.
fn last_journal(state: &AppState) -> Option<Id> {
    let text = std::fs::read_to_string(state.home.dir().join(LAST_FILE)).ok()?;
    id_from_hex(text.trim())
}

fn remember_last(state: &AppState, id: &Id) {
    // Only a convenience: if it can't be saved, the first journal opens.
    let _ = std::fs::write(state.home.dir().join(LAST_FILE), id_to_hex(id));
}

/// Open a journal, closing the one open before.
#[tauri::command]
pub async fn open_journal(state: State<'_, AppState>, id: String) -> Reply<JournalEntry> {
    let id = parse_id(&id)?;
    state.wait_ready().await;
    let local = shared_journal(&state, &id)?;
    let mut slot = state.slot();
    if let Some(old) = slot.take() {
        state.alerts.stop_watching(&old.id);
    }
    let name = journals::list(&state.home)
        .map_err(text)?
        .into_iter()
        .find(|j| j.id == id)
        .map(|j| j.name)
        .unwrap_or_default();
    let folder = journals::folder_for(&state.home, &id);
    let settings = settings::load(&folder, now_ms()).map_err(text)?;
    state.alerts.watch(id, local.clone());
    remember_last(&state, &id);
    *slot = Some(Opened {
        id,
        folder,
        local,
        settings,
        people: None,
    });
    Ok(JournalEntry {
        id: id_to_hex(&id),
        sigil: sigil(&id),
        name,
    })
}

/// The node opened every journal when the app started; use its copy, so
/// what sync brings and what you write go through one lock. If the node
/// could not start, open the journal here instead: you can still read and
/// write, just not sync.
pub fn shared_journal(state: &AppState, id: &Id) -> Reply<Shared> {
    if let Some(server) = state.server().as_ref() {
        return server.journal(id).ok_or_else(|| {
            "that journal could not be opened; is another program using it?".to_string()
        });
    }
    let open = journals::open(&state.home, &digest_hex(id)).map_err(text)?;
    journals::share(&state.home, open, KnownPeers::new()).map_err(text)
}

#[tauri::command]
pub async fn topics(state: State<'_, AppState>) -> Reply<Vec<TopicOut>> {
    let slot = state.slot();
    let opened = opened(&slot)?;
    let found = read::topics(&opened.local()?.store).map_err(text)?;
    Ok(found
        .into_iter()
        .map(|topic| TopicOut {
            open: opened.settings.drawer(&topic.id),
            topic,
        })
        .collect())
}

/// One page of a topic's posts, sorted your way. No topic: every topic.
#[tauri::command]
pub async fn posts(
    state: State<'_, AppState>,
    topic: Option<String>,
    start: usize,
) -> Reply<PostListOut> {
    let topic = topic.as_deref().map(parse_id).transpose()?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let sort = opened.settings.sort;
    let local = opened.local()?;
    let muted = state.muted(opened);
    let list =
        read::posts(&local.store, topic.as_ref(), sort, start, &muted, now_ms()).map_err(text)?;
    Ok(marked(opened, &local, list))
}

/// A page of posts with your marks: unread dots, open drawers, and stars.
pub fn marked(opened: &Opened, local: &Local, list: PostList) -> PostListOut {
    let ids: Vec<Id> = list
        .pinned
        .iter()
        .chain(&list.posts)
        .map(|p| p.id)
        .collect();
    let mine = match local.me.as_ref() {
        Some(me) => read::starred_among(&local.store, &ids, &me.identity),
        None => vec![false; ids.len()],
    };
    let mut stars = mine.into_iter();
    let mut with_marks = |items: Vec<PostItem>| -> Vec<PostOut> {
        items
            .into_iter()
            .map(|post| PostOut {
                unread: opened.settings.is_unread(&post.id, post.last_activity),
                open: opened.settings.drawer(&post.id),
                starred: stars.next().unwrap_or(false),
                watched: opened.settings.is_watched(&post.id),
                post,
            })
            .collect()
    };
    PostListOut {
        pinned: with_marks(list.pinned),
        posts: with_marks(list.posts),
        more: list.more,
        next: list.next,
    }
}

#[tauri::command]
pub async fn post(state: State<'_, AppState>, id: String) -> Reply<PostDetail> {
    let id = parse_id(&id)?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let found = read::post(&opened.local()?.store, &id).map_err(text)?;
    Ok(found)
}

#[tauri::command]
pub async fn comments(
    state: State<'_, AppState>,
    post: String,
    start: usize,
    newest: bool,
) -> Reply<CommentPage> {
    let post = parse_id(&post)?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let order = match newest {
        true => journal_store::CommentOrder::NewestFirst,
        false => journal_store::CommentOrder::OldestFirst,
    };
    let page = read::comments_order(&opened.local()?.store, &post, start, now_ms(), order)
        .map_err(text)?;
    Ok(page)
}

/// One comment, as when showing a quote.
#[tauri::command]
pub async fn comment(state: State<'_, AppState>, id: String) -> Reply<Option<CommentItem>> {
    let id = parse_id(&id)?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let found = read::comment(&opened.local()?.store, &id).map_err(text)?;
    Ok(found)
}

/// Hidden or held words, when you click to see them.
#[tauri::command]
pub async fn reveal(state: State<'_, AppState>, id: String) -> Reply<Option<Revealed>> {
    let id = parse_id(&id)?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let found = read::reveal(&opened.local()?.store, &id);
    Ok(found)
}

#[tauri::command]
pub async fn sort(state: State<'_, AppState>) -> Reply<Sort> {
    let slot = state.slot();
    Ok(opened(&slot)?.settings.sort)
}

#[tauri::command]
pub async fn set_sort(state: State<'_, AppState>, sort: Sort) -> Reply<()> {
    let mut slot = state.slot();
    let opened = opened_mut(&mut slot)?;
    opened.settings.sort = sort;
    opened.save_settings()
}

/// Remember that you opened or closed a topic or post drawer.
#[tauri::command]
pub async fn set_drawer(state: State<'_, AppState>, id: String, open: bool) -> Reply<()> {
    let id = parse_id(&id)?;
    let mut slot = state.slot();
    let opened = opened_mut(&mut slot)?;
    opened.settings.set_drawer(&id, open);
    opened.save_settings()
}

/// You opened a post: its dot goes away until something new comes.
#[tauri::command]
pub async fn mark_read(state: State<'_, AppState>, post: String, last_activity: u64) -> Reply<()> {
    let post = parse_id(&post)?;
    let mut slot = state.slot();
    let opened = opened_mut(&mut slot)?;
    opened.settings.mark_read(&post, last_activity);
    opened.save_settings()
}

/// Search the open journal's shown posts and comments. `order` is "best"
/// or "newest".
#[tauri::command]
pub async fn search(
    state: State<'_, AppState>,
    text: String,
    order: String,
    start: usize,
) -> Reply<SearchPage> {
    let order = match order.as_str() {
        "newest" => SearchOrder::Newest,
        _ => SearchOrder::Best,
    };
    let slot = state.slot();
    let opened = opened(&slot)?;
    let local = opened.local()?;
    read::search(&local.store, &text, order, start, now_ms()).map_err(text_of)
}

fn text_of(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Who you are in the open journal, and what you may do there.
#[tauri::command]
pub async fn you(state: State<'_, AppState>) -> Reply<You> {
    let slot = state.slot();
    let opened = opened(&slot)?;
    let local = opened.local()?;
    let me = local.me.as_ref().ok_or("you have no identity here")?;
    Ok(read::you(&local.store, &me.identity))
}

/// Did you star this post?
#[tauri::command]
pub async fn starred(state: State<'_, AppState>, post: String) -> Reply<bool> {
    let post = parse_id(&post)?;
    let slot = state.slot();
    let opened = opened(&slot)?;
    let local = opened.local()?;
    let me = local.me.as_ref().ok_or("you have no identity here")?;
    Ok(read::starred(&local.store, &post, &me.identity))
}

fn opened(slot: &Option<Opened>) -> Reply<&Opened> {
    slot.as_ref()
        .ok_or_else(|| "no journal is open".to_string())
}

fn opened_mut(slot: &mut Option<Opened>) -> Reply<&mut Opened> {
    slot.as_mut()
        .ok_or_else(|| "no journal is open".to_string())
}

pub fn parse_id(text: &str) -> Reply<Id> {
    id_from_hex(text).ok_or_else(|| "that is not an ID".to_string())
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}
