//! The status bar's call: what sync is doing with the open journal.

use std::time::Instant;

use journal_daemon::sync_status::{SyncStatus, sync_status};
use tauri::State;

use crate::state::AppState;

#[tauri::command]
pub async fn sync_state(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    if !state.is_ready() {
        return Ok(SyncStatus::Opening);
    }
    let Some(started) = state.server().as_ref().map(|s| s.started) else {
        return Ok(SyncStatus::Off);
    };
    let slot = state.slot();
    // The page says "Opening…" by itself while it opens one.
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    Ok(sync_status(
        &local.activity,
        local.peers.all().len(),
        started,
        Instant::now(),
    ))
}
