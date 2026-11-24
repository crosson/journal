//! What waits for a mod in the open journal.

use journal_daemon::waiting::{self, Waiting};
use tauri::State;

use crate::state::AppState;

#[tauri::command]
pub async fn waiting(state: State<'_, AppState>) -> Result<Waiting, String> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    Ok(waiting::waiting(&local.store))
}
