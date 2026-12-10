//! The open journal's info page, and making invites from it.

use journal_daemon::info::{JournalInfo, info};
use std::collections::BTreeMap;
use std::time::Instant;

use journal_core::journal::Images;
use journal_daemon::hex::to_hex;
use journal_daemon::links;
use journal_daemon::sign::now_ms;
use serde::Serialize;
use tauri::State;

use crate::blocking::why_text;
use crate::state::AppState;
use crate::writes::write_open;

type Reply<T> = Result<T, String>;

/// Most people one invite may let in, as the app offers.
const MAX_USES: u16 = 100;

/// The tiny policy read used while refreshing posts; full journal info is
/// much more work and is only needed for the info page.
#[tauri::command]
pub async fn image_policy(state: State<'_, AppState>) -> Reply<bool> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let knobs = local.store.state().current().knobs;
    Ok(knobs.protocol >= 2 && knobs.images == Images::Click)
}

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
    pub peers: Vec<PeerOut>,
}

/// One peer of this journal, for the info page.
#[derive(Serialize)]
pub struct PeerOut {
    pub node: String,
    /// The last try could not reach it.
    pub missed: bool,
    /// Why we ignore it for now, if we do.
    pub ignored_because: Option<&'static str>,
    pub blocked_by_hand: bool,
    /// It turned us away: it blocked us.
    pub blocked_us: bool,
}

#[tauri::command]
pub async fn journal_info(state: State<'_, AppState>) -> Reply<InfoOut> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let info = info(&local.store, &opened.folder, now_ms()).map_err(|e| e.to_string())?;
    let known = local.peers.all();
    let server = state.server();
    let blocks = server.as_ref().map(|s| s.node().blocks());
    let automatic: BTreeMap<_, _> = blocks
        .map(|b| b.automatic(Instant::now()))
        .unwrap_or_default()
        .into_iter()
        .collect();
    let peers = known
        .iter()
        .map(|peer| PeerOut {
            node: to_hex(&peer.id),
            missed: peer.misses > 0,
            ignored_because: automatic.get(&peer.id).map(|block| why_text(block.why)),
            blocked_by_hand: blocks.is_some_and(|b| b.is_blocked_by_hand(&peer.id)),
            blocked_us: blocks.is_some_and(|b| b.blocks_us(&peer.id, Instant::now())),
        })
        .collect();
    Ok(InfoOut {
        uses_gossip: !info.private,
        info,
        peers_known: known.len(),
        peers_missed: known.iter().filter(|p| p.misses > 0).count(),
        peers,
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
    write_open(&state, |writer| links::invite(writer, uses, &node))
}
