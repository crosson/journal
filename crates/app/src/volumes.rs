//! A journal's next volume, and archiving the old one (SPEC §7.2).

use journal_core::Id;
use journal_core::display::sigil;
use journal_daemon::DaemonError;
use journal_daemon::archive::{archive_facts, successor_start};
use journal_daemon::fork_join::join_fork_online;
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals;
use journal_daemon::links::{read_link, volume_link};
use journal_daemon::quorum::approvals_needed;
use journal_daemon::sign::now_ms;
use journal_daemon::successor::start_successor;
use journal_daemon::votes;
use journal_daemon::write::write_as;
use journal_sync::net::Shared;
use std::time::Instant;
use tauri::State;

use crate::commands::{JournalEntry, parse_id};
use crate::join::{name_of, serve};
use crate::state::AppState;
use crate::writes::write_open;

type Reply<T> = Result<T, String>;

/// Most months of posts a new volume may carry.
const MAX_MONTHS: u16 = 120;

/// Start the open journal's next volume and serve it. You stay in the
/// old one until it is archived.
#[tauri::command]
pub async fn start_volume(
    state: State<'_, AppState>,
    name: String,
    months: u16,
) -> Reply<JournalEntry> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("give the new volume a name".to_string());
    }
    if months == 0 || months > MAX_MONTHS {
        return Err(format!("carry 1 to {MAX_MONTHS} months of posts"));
    }
    let id = {
        let slot = state.slot();
        let opened = slot.as_ref().ok_or("no journal is open")?;
        let mine = journals::me_in(&state.home, &opened.id).map_err(|e| e.to_string())?;
        let local = opened.local()?;
        let store = start_successor(
            &state.home,
            &local.store,
            &mine,
            &local.identities,
            &name,
            months,
            now_ms(),
        )
        .map_err(|e| e.to_string())?;
        store.id()
    };
    if let Some(mut server) = state.take_server() {
        let added = server.add(&state.home, &id, &name).await;
        state.set_server(Some(server));
        added.map_err(|e| e.to_string())?;
    }
    Ok(JournalEntry {
        id: id_to_hex(&id),
        sigil: sigil(&id),
        name,
    })
}

/// Journals here that continue the open one.
#[tauri::command]
pub async fn volumes(state: State<'_, AppState>) -> Reply<Vec<JournalEntry>> {
    let old = state
        .slot()
        .as_ref()
        .map(|o| o.id)
        .ok_or("no journal is open")?;
    let mut found = Vec::new();
    for (id, name, local) in served(&state) {
        let Ok(local) = local.lock() else {
            continue;
        };
        if successor_start(&local.store, old).is_ok() {
            found.push(JournalEntry {
                id: id_to_hex(&id),
                sigil: sigil(&id),
                name,
            });
        }
    }
    Ok(found)
}

/// Archive the open journal, maybe naming the volume it continues in.
/// Done at once when no other admin must agree; otherwise proposed inside
/// the journal. Returns true when done.
#[tauri::command]
pub async fn archive_journal(state: State<'_, AppState>, successor: Option<String>) -> Reply<bool> {
    let old = state
        .slot()
        .as_ref()
        .map(|o| o.id)
        .ok_or("no journal is open")?;
    let successor = match successor {
        Some(text) => Some(volume_start(&state, parse_id(&text)?, old)?),
        None => None,
    };
    write_open(&state, |writer| -> Result<bool, DaemonError> {
        let facts = archive_facts(writer.store, successor)?;
        if approvals_needed(writer.store) == 0 {
            write_as(writer, &facts, None)?;
            return Ok(true);
        }
        votes::propose(writer, &facts)?;
        Ok(false)
    })
}

/// The next volume and its snapshot's last part. Its lock is let go before
/// the old journal's is taken.
fn volume_start(state: &AppState, next: Id, old: Id) -> Reply<(Id, Id)> {
    let local = served(state)
        .into_iter()
        .find(|(id, _, _)| *id == next)
        .map(|(_, _, local)| local)
        .ok_or("that volume isn't here")?;
    let local = local
        .lock()
        .map_err(|_| "the journal stopped working; please restart".to_string())?;
    let end = successor_start(&local.store, old).map_err(|e| e.to_string())?;
    Ok((next, end))
}

/// Every journal the node serves, so no lock is held while each is read.
fn served(state: &AppState) -> Vec<(Id, String, Shared)> {
    state
        .server()
        .as_ref()
        .map(|server| {
            server
                .served()
                .iter()
                .map(|s| (s.id, s.name.clone(), s.local.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Move to the new volume the open, archived journal continues in. You
/// are a member through the old one, so no invite or passphrase is needed.
#[tauri::command]
pub async fn join_volume(state: State<'_, AppState>) -> Reply<JournalEntry> {
    state.wait_ready().await;
    let (old, shared) = {
        let slot = state.slot();
        let opened = slot.as_ref().ok_or("no journal is open")?;
        (opened.id, opened.local.clone())
    };
    let blocks = state.server().as_ref().map(|s| s.node().blocks().clone());
    let text = {
        let local = shared
            .lock()
            .map_err(|_| "the journal stopped working; please restart".to_string())?;
        // The link names only a few peers, so put the ones that answer first.
        // Blocked peers are skipped by the join, so leave them out.
        let mut peers = local.peers.all().to_vec();
        if let Some(blocks) = &blocks {
            peers.retain(|p| !blocks.is_blocked(&p.id, Instant::now()));
        }
        peers.sort_by_key(|p| p.misses);
        let ids: Vec<[u8; 32]> = peers.iter().map(|p| p.id).collect();
        volume_link(&local.store, &ids).ok_or("this journal names no new volume")?
    };
    let link = read_link(&text).map_err(|e| e.to_string())?;
    let server = state
        .take_server()
        .ok_or("sync isn't running, so you can't join over the network")?;
    let joined = join_fork_online(&state.home, &link, old, Some(shared), None, server.node()).await;
    state.set_server(Some(server));
    let joined = joined.map_err(|e| e.to_string())?;
    serve(&state, &joined.journal).await?;
    Ok(JournalEntry {
        id: id_to_hex(&joined.journal),
        sigil: sigil(&joined.journal),
        name: name_of(&state, &joined.journal),
    })
}
