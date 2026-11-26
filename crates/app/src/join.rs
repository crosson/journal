//! The page's call to join a journal (SPEC §6.6): over the network from an
//! invite link, or from an export folder. Listed in build.rs and
//! capabilities/main.json.

use journal_core::Zeroizing;
use std::path::PathBuf;

use journal_core::Id;
use journal_core::display::sigil;
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals;
use journal_daemon::links::read_link;
use journal_daemon::net_join::join_online;
use journal_daemon::offline;
use journal_daemon::peer::parse_via;
use journal_daemon::seed_store::{self, SeedState};
use serde::Serialize;
use tauri::State;

use crate::commands::JournalEntry;
use crate::devices::renew_soon;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct JoinedOut {
    pub journal: JournalEntry,
    /// Your admit counts already. If not, it will after the next sync.
    pub member: bool,
}

/// Join with an invite link. `via` is an address to try first, for a
/// local network; `folder` joins from an export folder instead of the
/// network.
#[tauri::command]
pub async fn join_journal(
    state: State<'_, AppState>,
    link: String,
    passphrase: String,
    via: Option<String>,
    folder: Option<String>,
) -> Reply<JoinedOut> {
    let passphrase = Zeroizing::new(passphrase);
    state.wait_ready().await;
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    let seed = seed_store::unseal(&state.home, &passphrase).map_err(|e| e.to_string())?;
    let link = link.trim().to_string();
    let (id, member) = match folder.filter(|f| !f.trim().is_empty()) {
        Some(folder) => {
            let open = offline::join(&state.home, &seed, &link, &PathBuf::from(folder.trim()))
                .map_err(|e| e.to_string())?;
            (open.store.id(), true)
        }
        None => {
            let via = via
                .filter(|v| !v.trim().is_empty())
                .map(|v| parse_via(v.trim()))
                .transpose()
                .map_err(|e| e.to_string())?;
            // A fork or new volume is built from a journal the app has open.
            let parent_open = read_link(&link)
                .ok()
                .and_then(|l| l.from)
                .and_then(|from| state.server().as_ref().and_then(|s| s.journal(&from)));
            let server = state
                .take_server()
                .ok_or("sync isn't running, so you can't join over the network")?;
            let joined =
                join_online(&state.home, &seed, &link, via, server.node(), parent_open).await;
            state.set_server(Some(server));
            let joined = joined.map_err(|e| e.to_string())?;
            (joined.journal, joined.member)
        }
    };
    serve(&state, &id).await?;
    renew_soon(&state, &seed);
    Ok(JoinedOut {
        journal: JournalEntry {
            id: id_to_hex(&id),
            sigil: sigil(&id),
            name: name_of(&state, &id),
        },
        member,
    })
}

/// Start serving the new journal, so it syncs from now on.
pub(crate) async fn serve(state: &AppState, id: &Id) -> Reply<()> {
    let Some(mut server) = state.take_server() else {
        return Ok(());
    };
    let added = server.add(&state.home, id, &name_of(state, id)).await;
    state.set_server(Some(server));
    added.map_err(|e| e.to_string())
}

pub(crate) fn name_of(state: &AppState, id: &Id) -> String {
    journals::list(&state.home)
        .ok()
        .and_then(|all| all.into_iter().find(|j| j.id == *id))
        .map(|j| j.name)
        .unwrap_or_default()
}
