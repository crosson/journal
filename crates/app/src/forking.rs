//! The page's calls for forking (SPEC §7.4): who's in the journal, and
//! making the fork. Listed in build.rs and capabilities/main.json.

use journal_core::display::sigil;
use journal_daemon::fork::{ForkPlan, fork};
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals;
use journal_daemon::links;
use journal_daemon::read::{self, MemberItem};
use journal_store::IdentityStore;
use serde::Serialize;
use tauri::State;

use crate::commands::{JournalEntry, parse_id, shared_journal};
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Everyone in the open journal, for picking co-admins.
#[tauri::command]
pub async fn members(state: State<'_, AppState>) -> Reply<Vec<MemberItem>> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    Ok(read::members(&local.store))
}

#[derive(Serialize)]
pub struct Forked {
    pub journal: JournalEntry,
    /// A link for the parent's members: they join with no invite.
    pub link: Option<String>,
}

/// Fork a journal at its latest entries, with you and `co_admins` as its
/// admins, and start serving it.
#[tauri::command]
pub async fn fork_journal(
    state: State<'_, AppState>,
    parent: String,
    name: String,
    private: bool,
    co_admins: Vec<String>,
    keep_mods: bool,
) -> Reply<Forked> {
    state.wait_ready().await;
    let parent = parse_id(&parent)?;
    let co_admins = co_admins
        .iter()
        .map(|id| parse_id(id))
        .collect::<Reply<Vec<_>>>()?;
    let me = journals::me_in(&state.home, &parent).map_err(|e| e.to_string())?;
    let identities = IdentityStore::open(&state.home.identities_dir())
        .and_then(|store| store.load_all())
        .map_err(|e| e.to_string())?;
    let plan = ForkPlan {
        name,
        private,
        co_admins,
        keep_mods,
    };
    let id = {
        // The node holds the parent open; fork from its copy.
        let shared = shared_journal(&state, &parent)?;
        let local = shared.lock().map_err(|_| "the journal stopped working")?;
        let made =
            fork(&state.home, &local.store, me, identities, &plan).map_err(|e| e.to_string())?;
        made.store.id()
    };
    if let Some(mut server) = state.take_server() {
        let added = server.add(&state.home, &id, plan.name.trim()).await;
        state.set_server(Some(server));
        added.map_err(|e| e.to_string())?;
    }
    let link = share(&state, &id)?;
    Ok(Forked {
        journal: JournalEntry {
            id: id_to_hex(&id),
            sigil: sigil(&id),
            name: plan.name.trim().to_string(),
        },
        link,
    })
}

fn share(state: &AppState, id: &journal_core::Id) -> Reply<Option<String>> {
    let Some(node) = state.server().as_ref().map(|s| s.node().id()) else {
        return Ok(None);
    };
    let shared = shared_journal(state, id)?;
    let local = shared.lock().map_err(|_| "the journal stopped working")?;
    Ok(Some(links::share_link(&local.store, &node)))
}
