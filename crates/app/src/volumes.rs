//! A journal's next volume, and archiving the old one (SPEC §7.2).

use journal_core::Id;
use journal_core::display::sigil;
use journal_daemon::archive::{archive_facts, successor_start};
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals;
use journal_daemon::quorum::approvals_needed;
use journal_daemon::sign::now_ms;
use journal_daemon::successor::start_successor;
use journal_daemon::votes;
use journal_daemon::write::{write_as, writer_for};
use journal_sync::net::Shared;
use tauri::State;

use crate::commands::{JournalEntry, parse_id};
use crate::state::AppState;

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
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mut local = opened.local()?;
    let facts = archive_facts(&local.store, successor).map_err(|e| e.to_string())?;
    let alone = approvals_needed(&local.store) == 0;
    let mut writer = writer_for(&mut local).map_err(|e| e.to_string())?;
    if alone {
        write_as(&mut writer, &facts, None).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    votes::propose(&mut writer, &facts).map_err(|e| e.to_string())?;
    Ok(false)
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
