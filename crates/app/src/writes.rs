//! The page's write calls: posting, commenting, editing, deleting,
//! starring, and mod actions. Each one is listed in build.rs and in
//! capabilities/main.json. Core decides who may do what; a refusal comes
//! back as a short message.

use journal_core::Id;
use journal_core::journal::ReasonCode;
use journal_daemon::hex::id_to_hex;
use journal_daemon::petnames;
use journal_daemon::read;
use journal_daemon::write::{Writer, writer_for};
use journal_daemon::{DaemonError, content, moderate};
use journal_sync::net::Shared;
use tauri::State;

use crate::commands::parse_id;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

#[tauri::command]
pub async fn new_post(
    state: State<'_, AppState>,
    topic: String,
    title: String,
    text: String,
    mentions: Vec<String>,
) -> Reply<String> {
    let topic = parse_id(&topic)?;
    let mentions = parse_ids(&mentions)?;
    write(&state, |writer| {
        content::post(writer, &topic, &title, &text, &mentions)
    })
}

fn parse_ids(ids: &[String]) -> Reply<Vec<Id>> {
    ids.iter().map(|id| parse_id(id)).collect()
}

#[tauri::command]
pub async fn add_comment(
    state: State<'_, AppState>,
    post: String,
    text: String,
    quotes: Vec<String>,
    mentions: Vec<String>,
) -> Reply<String> {
    let post = parse_id(&post)?;
    let quotes = parse_ids(&quotes)?;
    let mentions = parse_ids(&mentions)?;
    let id = write(&state, |writer| {
        content::comment(writer, &post, &text, &quotes, &mentions)
    })?;
    remember_people(&state, &post, &quotes);
    Ok(id)
}

/// Replying to someone is trusting them a little: the post's author and
/// everyone you quoted get a petname if they have none (SPEC §5.4).
fn remember_people(state: &AppState, post: &Id, quotes: &[Id]) {
    let slot = state.slot();
    let Some(opened) = slot.as_ref() else {
        return;
    };
    let Ok(local) = opened.local() else {
        return;
    };
    let Some(me) = local.me.as_ref() else {
        return;
    };
    let people = read::replied_to(&local.store, post, quotes, &me.identity);
    let mut names = state.petnames();
    let mut added = false;
    for person in people {
        // Their own name if they gave one, else their "~name" (SPEC §5.4).
        let profile = local.identity_store.profile(&person).ok().flatten();
        let default = profile
            .and_then(|p| p.display_name)
            .unwrap_or_else(|| read::name_of(&person));
        added |= names.remember(&person, &default);
    }
    // The comment is in; a petname that fails to save is only a hint lost.
    if added {
        let _ = petnames::save(&state.home, &names);
    }
}

/// A new version of your post or comment. Only posts have a title.
#[tauri::command]
pub async fn edit(
    state: State<'_, AppState>,
    target: String,
    title: Option<String>,
    text: String,
    mentions: Vec<String>,
) -> Reply<String> {
    let target = parse_id(&target)?;
    let mentions = parse_ids(&mentions)?;
    write(&state, |writer| {
        content::edit(writer, &target, title.as_deref(), &text, &mentions)
    })
}

#[tauri::command]
pub async fn delete(state: State<'_, AppState>, target: String) -> Reply<String> {
    let target = parse_id(&target)?;
    write(&state, |writer| content::delete(writer, &target))
}

#[tauri::command]
pub async fn star(state: State<'_, AppState>, post: String, on: bool) -> Reply<String> {
    let post = parse_id(&post)?;
    write(&state, |writer| content::star(writer, &post, on))
}

/// Let a held post or comment show, or let a member off probation.
#[tauri::command]
pub async fn approve(state: State<'_, AppState>, target: String) -> Reply<String> {
    let target = parse_id(&target)?;
    write(&state, |writer| moderate::approve(writer, &target))
}

#[tauri::command]
pub async fn hide(state: State<'_, AppState>, target: String, reason: String) -> Reply<String> {
    let target = parse_id(&target)?;
    let reason = parse_reason(&reason)?;
    write(&state, |writer| moderate::hide(writer, &target, reason))
}

#[tauri::command]
pub async fn unhide(state: State<'_, AppState>, target: String) -> Reply<String> {
    let target = parse_id(&target)?;
    write(&state, |writer| moderate::unhide(writer, &target))
}

/// Pin with a reason; unpin with none.
#[tauri::command]
pub async fn pin(
    state: State<'_, AppState>,
    post: String,
    reason: Option<String>,
) -> Reply<String> {
    let post = parse_id(&post)?;
    let reason = reason.as_deref().map(parse_reason).transpose()?;
    write(&state, |writer| moderate::pin(writer, &post, reason))
}

/// Lock with a reason; unlock with none.
#[tauri::command]
pub async fn lock(
    state: State<'_, AppState>,
    post: String,
    reason: Option<String>,
) -> Reply<String> {
    let post = parse_id(&post)?;
    let reason = reason.as_deref().map(parse_reason).transpose()?;
    write(&state, |writer| moderate::lock(writer, &post, reason))
}

/// Sign one entry as you in the open journal, and give back its ID.
pub(crate) fn write(
    state: &AppState,
    action: impl FnOnce(&mut Writer<'_>) -> Result<Id, DaemonError>,
) -> Reply<String> {
    let id = write_open(state, action)?;
    Ok(id_to_hex(&id))
}

/// Sign as you in the open journal. Don't call it while holding the slot.
pub(crate) fn write_open<T, E: ToString>(
    state: &AppState,
    action: impl FnOnce(&mut Writer<'_>) -> Result<T, E>,
) -> Reply<T> {
    let (journal, local) = {
        let slot = state.slot();
        let opened = slot.as_ref().ok_or("no journal is open")?;
        (opened.id, opened.local.clone())
    };
    write_in(state, &journal, &local, action)
}

/// Sign as you in this journal, through the lock sync shares, then tell
/// its peers. Every write in the app comes here, so none is left for the
/// slow re-sync (SPEC §14.4).
pub(crate) fn write_in<T, E: ToString>(
    state: &AppState,
    journal: &Id,
    local: &Shared,
    action: impl FnOnce(&mut Writer<'_>) -> Result<T, E>,
) -> Reply<T> {
    let (done, wrote) = {
        let mut local = local
            .lock()
            .map_err(|_| "the journal stopped working; please restart".to_string())?;
        let mut writer = writer_for(&mut local).map_err(|e| e.to_string())?;
        let done = action(&mut writer).map_err(|e| e.to_string());
        (done, writer.wrote)
    };
    // An action can fail after some of its entries went in; those count.
    announce(state, journal, &wrote);
    done
}

fn announce(state: &AppState, journal: &Id, ids: &[Id]) {
    if ids.is_empty() {
        return;
    }
    if let Some(server) = state.server().as_ref() {
        server.node().announce(journal, ids);
    }
}

pub(crate) fn parse_reason(name: &str) -> Reply<ReasonCode> {
    ReasonCode::from_name(name).map_err(|_| "pick a reason".to_string())
}
