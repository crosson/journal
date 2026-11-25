//! Which journals this computer keeps (SPEC §12.2): putting one away,
//! bringing it back, and deleting it from here. Local only.

use journal_core::Id;
use journal_core::display::sigil;
use journal_daemon::delete_local::{delete_local, sharing_key};
use journal_daemon::hex::id_to_hex;
use journal_daemon::put_away;
use tauri::State;

use crate::commands::{JournalEntry, parse_id};
use crate::join::{name_of, serve};
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Put a journal away: off the list, and no more syncing.
#[tauri::command]
pub async fn put_away_journal(state: State<'_, AppState>, id: String) -> Reply<()> {
    let id = parse_id(&id)?;
    stop_serving(&state, &id)?;
    put_away::put_away(&state.home, &id).map_err(|e| e.to_string())
}

/// The journals you put away, by name.
#[tauri::command]
pub async fn put_away_journals(state: State<'_, AppState>) -> Reply<Vec<JournalEntry>> {
    let hidden = put_away::hidden(&state.home).map_err(|e| e.to_string())?;
    Ok(hidden
        .into_iter()
        .map(|j| JournalEntry {
            id: id_to_hex(&j.id),
            sigil: sigil(&j.id),
            name: j.name,
        })
        .collect())
}

/// Bring a journal back onto the list, and sync it again.
#[tauri::command]
pub async fn bring_back_journal(state: State<'_, AppState>, id: String) -> Reply<JournalEntry> {
    state.wait_ready().await;
    let id = parse_id(&id)?;
    put_away::bring_back(&state.home, &id).map_err(|e| e.to_string())?;
    serve(&state, &id).await?;
    Ok(JournalEntry {
        id: id_to_hex(&id),
        sigil: sigil(&id),
        name: name_of(&state, &id),
    })
}

/// Other journals here that use the same identity, so its key would stay.
#[tauri::command]
pub async fn key_kept_for(state: State<'_, AppState>, id: String) -> Reply<Vec<String>> {
    let id = parse_id(&id)?;
    let sharing = sharing_key(&state.home, &id).map_err(|e| e.to_string())?;
    Ok(sharing.into_iter().map(|j| j.name).collect())
}

/// Delete a journal from this computer. This can't be undone here.
#[tauri::command]
pub async fn delete_journal(state: State<'_, AppState>, id: String) -> Reply<()> {
    let id = parse_id(&id)?;
    stop_serving(&state, &id)?;
    delete_local(&state.home, &id).map_err(|e| e.to_string())
}

/// Stop syncing a journal. Not the open one: open another first.
fn stop_serving(state: &AppState, id: &Id) -> Reply<()> {
    if state.slot().as_ref().is_some_and(|o| o.id == *id) {
        return Err("open another journal first".to_string());
    }
    state.alerts.stop_watching(id);
    match state.server().as_mut() {
        Some(server) => server.remove(&state.home, id).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
