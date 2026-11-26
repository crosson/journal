//! The page's call to found a journal (SPEC §6.8). Listed in build.rs and
//! capabilities/main.json.

use journal_core::Zeroizing;
use journal_core::display::sigil;
use journal_core::journal::Admission;
use journal_daemon::found::{Plan, Probation, Template, found};
use journal_daemon::hex::id_to_hex;
use journal_daemon::links;
use journal_daemon::seed_store::{self, SeedState};
use journal_daemon::write::writer_for;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::{JournalEntry, shared_journal};
use crate::devices::renew_soon;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// How many people the first invite lets in.
const FIRST_INVITE_USES: u16 = 10;

/// The wizard's answers, as the page sends them.
#[derive(Deserialize)]
pub struct PlanIn {
    pub name: String,
    pub description: String,
    /// "classic" or "blank".
    pub template: String,
    pub private: bool,
    /// "invite", "approval", or "open".
    pub admission: String,
    /// "light", "standard", or "strict".
    pub probation: String,
}

#[derive(Serialize)]
pub struct Founded {
    pub journal: JournalEntry,
    /// The first invite link, if sync is running to share it.
    pub invite: Option<String>,
}

/// Found a journal with a fresh identity from your seed, start serving it,
/// and make its first invite.
#[tauri::command]
pub async fn create_journal(
    state: State<'_, AppState>,
    plan: PlanIn,
    passphrase: String,
) -> Reply<Founded> {
    let passphrase = Zeroizing::new(passphrase);
    state.wait_ready().await;
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    let plan = read_plan(plan)?;
    // The seed is needed only for this, so keep it in this block alone.
    let open = {
        let seed = seed_store::unseal(&state.home, &passphrase).map_err(|e| e.to_string())?;
        let open = found(&state.home, &seed, &plan).map_err(|e| e.to_string())?;
        renew_soon(&state, &seed);
        open
    };
    let id = open.store.id();
    // Close our copy, so the node can open and serve it.
    drop(open);
    if let Some(mut server) = state.take_server() {
        let added = server.add(&state.home, &id, plan.name.trim()).await;
        state.set_server(Some(server));
        added.map_err(|e| e.to_string())?;
    }
    let invite = first_invite(&state, &id)?;
    Ok(Founded {
        journal: JournalEntry {
            id: id_to_hex(&id),
            sigil: sigil(&id),
            name: plan.name.trim().to_string(),
        },
        invite,
    })
}

/// An invite link naming our node, so people can join over the network.
fn first_invite(state: &AppState, id: &journal_core::Id) -> Reply<Option<String>> {
    let Some(node) = state.server().as_ref().map(|s| s.node().id()) else {
        return Ok(None);
    };
    let local = shared_journal(state, id)?;
    let mut local = local
        .lock()
        .map_err(|_| "the journal stopped working".to_string())?;
    let mut writer = writer_for(&mut local).map_err(|e| e.to_string())?;
    let link = links::invite(&mut writer, FIRST_INVITE_USES, &node).map_err(|e| e.to_string())?;
    Ok(Some(link))
}

fn read_plan(plan: PlanIn) -> Reply<Plan> {
    let template = match plan.template.as_str() {
        "classic" => Template::Classic,
        "blank" => Template::Blank,
        _ => return Err("pick a template".to_string()),
    };
    let admission = Admission::from_name(&plan.admission).map_err(|_| "pick how people get in")?;
    let probation = match plan.probation.as_str() {
        "light" => Probation::Light,
        "standard" => Probation::Standard,
        "strict" => Probation::Strict,
        _ => return Err("pick how new members start".to_string()),
    };
    Ok(Plan {
        name: plan.name,
        description: plan.description,
        template,
        private: plan.private,
        admission,
        probation,
    })
}
