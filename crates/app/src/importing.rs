//! First run: import an identity made on a website (SPEC §4.4). Follow the
//! journal from its link, find who the 24 words made, then import and lock
//! the seed. Listed in build.rs and capabilities/main.json.

use journal_core::display::{proquint_name, sigil};
use journal_core::identity::DeviceKind;
use journal_core::{Id, Seed, Zeroizing};
use journal_daemon::DaemonError;
use journal_daemon::follow::follow_online;
use journal_daemon::hex::{id_from_hex, id_to_hex};
use journal_daemon::links::read_link;
use journal_daemon::seed_store::{self, SeedState};
use journal_daemon::sign::now_ms;
use journal_daemon::{json, web_import};
use serde::Serialize;
use tauri::State;

use crate::commands::JournalEntry;
use crate::join::{name_of, serve};
use crate::seed::tidy_words;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Who the words made, to check before importing.
#[derive(Serialize)]
pub struct FoundOut {
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: journal_core::display::Sigil,
    pub devices: Vec<DeviceOut>,
}

#[derive(Serialize)]
pub struct DeviceOut {
    /// The cert's ID: what `keep` names.
    pub cert: String,
    /// Like "web 1".
    pub label: String,
    /// "web", "app", or "seed".
    pub kind: &'static str,
}

/// Fetch the journal in the link, and follow it for now. Returns its ID.
#[tauri::command]
pub async fn import_fetch(state: State<'_, AppState>, link: String) -> Reply<String> {
    first_run_only(&state)?;
    state.wait_ready().await;
    let link = read_link(link.trim()).map_err(|e| e.to_string())?;
    let server = state
        .take_server()
        .ok_or("sync isn't running, so the journal can't be fetched")?;
    let fetched = follow_online(&state.home, &link, None, server.node()).await;
    state.set_server(Some(server));
    match fetched {
        // Fetched on an earlier try: go on with it.
        Ok(_) | Err(DaemonError::AlreadyHere) => Ok(id_to_hex(&link.journal)),
        Err(error) => Err(error.to_string()),
    }
}

/// Who these words made in that journal, and their devices.
#[tauri::command]
pub async fn import_find(
    state: State<'_, AppState>,
    journal: String,
    words: String,
) -> Reply<FoundOut> {
    first_run_only(&state)?;
    let seed = seed_of(&Zeroizing::new(words))?;
    let journal = id_from_hex(&journal).ok_or("that isn't a journal")?;
    let found = web_import::find(&state.home, &seed, &journal).map_err(not_found)?;
    let devices = found
        .devices
        .iter()
        .map(|device| DeviceOut {
            cert: id_to_hex(&device.cert),
            label: device.label.clone(),
            kind: kind_name(device.kind),
        })
        .collect();
    Ok(FoundOut {
        name: format!("~{}", proquint_name(&found.identity)),
        sigil: sigil(&found.identity),
        devices,
    })
}

/// Import, keeping the devices named, then lock the seed. Import comes
/// first, so a failure leaves nothing to undo.
#[tauri::command]
pub async fn import_finish(
    state: State<'_, AppState>,
    journal: String,
    words: String,
    passphrase: String,
    keep: Vec<String>,
) -> Reply<JournalEntry> {
    first_run_only(&state)?;
    let (words, passphrase) = (Zeroizing::new(words), Zeroizing::new(passphrase));
    let seed = seed_of(&words)?;
    let journal = id_from_hex(&journal).ok_or("that isn't a journal")?;
    let keep: Vec<Id> = keep.iter().filter_map(|cert| id_from_hex(cert)).collect();
    web_import::import(&state.home, &seed, &journal, &keep, now_ms()).map_err(|e| e.to_string())?;
    seed_store::seal(&state.home, &seed, &passphrase).map_err(|e| e.to_string())?;
    serve(&state, &journal).await?;
    Ok(JournalEntry {
        id: id_to_hex(&journal),
        sigil: sigil(&journal),
        name: name_of(&state, &journal),
    })
}

/// Importing needs an app with no seed yet (SPEC §4.4).
fn first_run_only(state: &AppState) -> Reply<()> {
    match seed_store::seed_state(&state.home) {
        SeedState::None => Ok(()),
        _ => Err("this app has a seed already; importing needs a new data folder".to_string()),
    }
}

fn seed_of(words: &str) -> Reply<Seed> {
    Seed::from_words(&Zeroizing::new(tidy_words(words)))
        .map_err(|_| "those aren't 24 seed words; check each one".to_string())
}

fn not_found(error: DaemonError) -> String {
    match error {
        DaemonError::NotAMember => {
            "nobody in this journal was made from these words; check the words and the link"
                .to_string()
        }
        other => other.to_string(),
    }
}

fn kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::App => "app",
        DeviceKind::Web => "web",
        DeviceKind::Seed => "seed",
    }
}
