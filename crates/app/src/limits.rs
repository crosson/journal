//! Network limits for the Advanced drawer. They take effect the next time
//! sync starts.

use journal_daemon::network_limits;
use journal_sync::limits::NetLimits;
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct LimitsOut {
    pub sessions: usize,
    pub sessions_each: usize,
    pub remembered: usize,
    pub defaults: [usize; 3],
}

#[tauri::command]
pub async fn network_limits(state: State<'_, AppState>) -> Reply<LimitsOut> {
    let saved = network_limits::load(&state.home);
    let defaults = NetLimits::default();
    Ok(LimitsOut {
        sessions: saved.sessions,
        sessions_each: saved.sessions_each,
        remembered: saved.remembered,
        defaults: [
            defaults.sessions,
            defaults.sessions_each,
            defaults.remembered,
        ],
    })
}

#[tauri::command]
pub async fn set_network_limits(
    state: State<'_, AppState>,
    sessions: usize,
    sessions_each: usize,
    remembered: usize,
) -> Reply<()> {
    let limits = NetLimits {
        sessions,
        sessions_each,
        remembered,
    };
    network_limits::save(&state.home, &limits).map_err(|e| e.to_string())
}
