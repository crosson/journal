//! Nodes you blocked by hand (SPEC §15.4): saved on this computer, used by
//! every journal. A blocked node learns it only when it tries to sync.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use journal_daemon::blocked_nodes::{self, Node};
use journal_daemon::hex::{from_typed_hex, to_hex};
use journal_daemon::node_key::our_node_id;
use journal_sync::blocks::Why;
use serde::Serialize;
use tauri::State;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

static CHANGING: Mutex<()> = Mutex::new(());

/// The nodes you blocked, as hex.
#[tauri::command]
pub async fn blocked_nodes(state: State<'_, AppState>) -> Reply<Vec<String>> {
    Ok(blocked_nodes::read(&state.home)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|n| to_hex(n))
        .collect())
}

/// A node this app blocked by itself for a while.
#[derive(Serialize)]
pub struct AutoBlockOut {
    pub node: String,
    pub minutes_left: u64,
    pub why: &'static str,
}

/// Nodes blocked for now without you asking, soonest to end first.
#[tauri::command]
pub async fn automatic_blocks(state: State<'_, AppState>) -> Reply<Vec<AutoBlockOut>> {
    let server = state.server();
    let Some(server) = server.as_ref() else {
        return Ok(Vec::new());
    };
    let now = Instant::now();
    let mut found = server.node().blocks().automatic(now);
    found.sort_by_key(|(_, block)| block.until);
    Ok(found
        .iter()
        .map(|(node, block)| AutoBlockOut {
            node: to_hex(node),
            minutes_left: block.until.duration_since(now).as_secs().div_ceil(60),
            why: why_text(block.why),
        })
        .collect())
}

pub fn why_text(why: Why) -> &'static str {
    match why {
        Why::BadData => "it sent data that breaks the rules",
        Why::TooManySessions => "it opened too many sessions at once",
    }
}

/// Block a node, as typed or pasted.
#[tauri::command]
pub async fn block_node(state: State<'_, AppState>, node: String) -> Reply<()> {
    let node = parse_node(&node)?;
    let ours = our_node_id(&state.home).map_err(|e| e.to_string())?;
    if ours == node {
        return Err("that is this computer".to_string());
    }
    change(&state, |nodes| {
        nodes.insert(node);
    })
}

#[tauri::command]
pub async fn unblock_node(state: State<'_, AppState>, node: String) -> Reply<()> {
    let node = parse_node(&node)?;
    change(&state, |nodes| {
        nodes.remove(&node);
    })
}

fn parse_node(text: &str) -> Reply<Node> {
    from_typed_hex(text)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "that is not a node ID: it is 64 letters and digits".to_string())
}

/// Save the change, then use it at once if sync is running.
fn change(state: &AppState, edit: impl FnOnce(&mut BTreeSet<Node>)) -> Reply<()> {
    // Two clicks at once must not both read, then each save over the other.
    let _one_at_a_time = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    let mut nodes = blocked_nodes::read(&state.home).map_err(|e| e.to_string())?;
    edit(&mut nodes);
    blocked_nodes::save(&state.home, &nodes).map_err(|e| e.to_string())?;
    if let Some(server) = state.server().as_ref() {
        server.node().blocks().set_by_hand(nodes);
    }
    Ok(())
}
