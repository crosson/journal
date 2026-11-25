//! The page's calls for notifications (SPEC §12.1): your notices, marking
//! them seen, watching posts, and how much to be told. Each one is listed
//! in build.rs and in capabilities/main.json.

use journal_daemon::notices::{self, Notice, NotifyLevel};
use journal_daemon::sign::now_ms;
use serde::Serialize;
use tauri::State;

use crate::commands::parse_id;
use crate::state::{AppState, Opened};

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct NoticeOut {
    #[serde(flatten)]
    pub notice: Notice,
    pub seen: bool,
}

#[derive(Serialize)]
pub struct NoticesOut {
    pub notices: Vec<NoticeOut>,
    /// How many are not seen yet: the number on the bell.
    pub unseen: usize,
    pub level: NotifyLevel,
}

/// Your notices in the open journal, newest first.
#[tauri::command]
pub async fn notices(state: State<'_, AppState>) -> Reply<NoticesOut> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let found = find(&state, opened)?;
    let notices: Vec<NoticeOut> = found
        .into_iter()
        .map(|notice| NoticeOut {
            seen: opened.settings.is_seen(&notice.id, notice.time),
            notice,
        })
        .collect();
    let unseen = notices.iter().filter(|n| !n.seen).count();
    Ok(NoticesOut {
        notices,
        unseen,
        level: opened.settings.notify,
    })
}

/// You looked at your notices: they are all seen now.
#[tauri::command]
pub async fn mark_notices_seen(state: State<'_, AppState>) -> Reply<()> {
    let mut slot = state.slot();
    let opened = slot.as_mut().ok_or("no journal is open")?;
    for notice in find(&state, opened)? {
        opened.settings.mark_seen(&notice.id, notice.time);
    }
    opened.save_settings()
}

/// Watch a post to hear of its new comments. Your own are always watched.
#[tauri::command]
pub async fn set_watch(state: State<'_, AppState>, post: String, on: bool) -> Reply<()> {
    let post = parse_id(&post)?;
    let mut slot = state.slot();
    let opened = slot.as_mut().ok_or("no journal is open")?;
    opened.settings.set_watched(&post, on);
    opened.save_settings()
}

#[tauri::command]
pub async fn set_notify_level(state: State<'_, AppState>, level: NotifyLevel) -> Reply<()> {
    let mut slot = state.slot();
    let opened = slot.as_mut().ok_or("no journal is open")?;
    opened.settings.notify = level;
    opened.save_settings()
}

fn find(state: &AppState, opened: &Opened) -> Reply<Vec<Notice>> {
    let local = opened.local()?;
    let me = local.me.as_ref().ok_or("you have no identity here")?;
    let watched = opened.settings.watched();
    let level = opened.settings.notify;
    Ok(notices::notices(
        &local.store,
        &me.identity,
        &watched,
        level,
        &state.muted(opened),
        now_ms(),
    ))
}
