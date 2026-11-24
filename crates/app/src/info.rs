//! The open journal's info page, and making invites from it.

use journal_daemon::info::{JournalInfo, info};
use journal_daemon::links;
use journal_daemon::sign::now_ms;
use journal_daemon::write::writer_for;
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Most people one invite may let in, as the app offers.
const MAX_USES: u16 = 100;

#[derive(Serialize)]
pub struct InfoOut {
    #[serde(flatten)]
    pub info: JournalInfo,
    /// Peers this journal knows (at most 64, SPEC §14.2).
    pub peers_known: usize,
    /// Of those, ones the last try could not reach.
    pub peers_missed: usize,
    /// Public journals hear news by gossip; private ones only sync on a
    /// timer, so they don't show who is active (SPEC §14.7).
    pub uses_gossip: bool,
}

#[tauri::command]
pub async fn journal_info(state: State<'_, AppState>) -> Reply<InfoOut> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let info = info(&local.store, &opened.folder, now_ms()).map_err(|e| e.to_string())?;
    let peers = local.peers.all();
    Ok(InfoOut {
        uses_gossip: !info.private,
        info,
        peers_known: peers.len(),
        peers_missed: peers.iter().filter(|p| p.misses > 0).count(),
    })
}

/// A link that lets `uses` people join. It names this computer, so they
/// can reach you to join.
#[tauri::command]
pub async fn make_invite(state: State<'_, AppState>, uses: u16) -> Reply<String> {
    if uses == 0 || uses > MAX_USES {
        return Err(format!("an invite is for 1 to {MAX_USES} people"));
    }
    let node = state
        .server()
        .as_ref()
        .map(|s| s.node().id())
        .ok_or("sync isn't running, so no one could join through you")?;
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mut local = opened.local()?;
    let mut writer = writer_for(&mut local).map_err(|e| e.to_string())?;
    links::invite(&mut writer, uses, &node).map_err(|e| e.to_string())
}
