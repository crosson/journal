//! Your devices in the open journal, renewing their certs, and changing
//! your passphrase.

use journal_core::Zeroizing;
use journal_core::{Id, Seed};
use journal_daemon::devices::{self, DeviceItem};
use journal_daemon::journals;
use journal_daemon::pairing::{self, PairPreview};
use journal_daemon::seed_store::{self, SeedState};
use journal_daemon::sign::now_ms;
use journal_daemon::turn_off;
use journal_sync::net::Shared;
use tauri::State;

use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Your devices in the open journal, this one first.
#[tauri::command]
pub async fn devices(state: State<'_, AppState>) -> Reply<Vec<DeviceItem>> {
    let id = open_id(&state)?;
    let mine = journals::me_in(&state.home, &id).map_err(|e| e.to_string())?;
    devices::devices(&state.home, &mine).map_err(|e| e.to_string())
}

/// Give this device a fresh year in the open journal, and renew any
/// other cert of yours that expires soon.
#[tauri::command]
pub async fn renew_device(state: State<'_, AppState>, passphrase: String) -> Reply<()> {
    let passphrase = Zeroizing::new(passphrase);
    let id = open_id(&state)?;
    let mine = journals::me_in(&state.home, &id).map_err(|e| e.to_string())?;
    let seed = open_seed(&state, &passphrase)?;
    devices::renew(&state.home, &seed, &mine, now_ms()).map_err(|e| e.to_string())?;
    renew_soon(&state, &seed);
    reload_identities(&state);
    Ok(())
}

/// What a pasted pair code would pair, before you say yes (SPEC §4.4).
#[tauri::command]
pub async fn preview_pair(state: State<'_, AppState>, code: String) -> Reply<PairPreview> {
    pairing::preview(&state.home, &code).map_err(|e| e.to_string())
}

/// Let the browser in a pair code post as you in its journal for 30 days,
/// and send the cert out at once.
#[tauri::command]
pub async fn pair_browser(
    state: State<'_, AppState>,
    code: String,
    passphrase: String,
) -> Reply<()> {
    let passphrase = Zeroizing::new(passphrase);
    let journal = pairing::preview(&state.home, &code)
        .map_err(|e| e.to_string())?
        .journal;
    let seed = open_seed(&state, &passphrase)?;
    pairing::pair(&state.home, &seed, &code, now_ms()).map_err(|e| e.to_string())?;
    renew_soon(&state, &seed);
    reload_identities(&state);
    if let Some(server) = state.server().as_ref() {
        server.node().sync_soon(&journal);
    }
    Ok(())
}

/// Turn off one of your devices here: it can't sign anything new, and
/// what it wrote so far stays (SPEC §4.5).
#[tauri::command]
pub async fn turn_off_device(
    state: State<'_, AppState>,
    cert: String,
    passphrase: String,
) -> Reply<()> {
    let passphrase = Zeroizing::new(passphrase);
    let cert = crate::commands::parse_id(&cert)?;
    let id = open_id(&state)?;
    let mine = journals::me_in(&state.home, &id).map_err(|e| e.to_string())?;
    let device = turn_off::device_of(&state.home, &mine, &cert).map_err(|e| e.to_string())?;
    let served = covered_journals(&state, device.journals.as_deref());
    let mut cut = Vec::new();
    for shared in served.iter().map(|(_, shared)| shared) {
        let local = shared.lock().map_err(|_| "a journal is busy".to_string())?;
        cut.extend(turn_off::last_entries(&local.store, &mine.id, &device.key));
    }
    let seed = open_seed(&state, &passphrase)?;
    turn_off::turn_off(&state.home, &seed, &mine, &device.key, cut).map_err(|e| e.to_string())?;
    renew_soon(&state, &seed);
    reload_identities(&state);
    if let Some(server) = state.server().as_ref() {
        for (journal, _) in &served {
            server.node().sync_soon(journal);
        }
    }
    Ok(())
}

/// The journals open here that a device's certs cover. None means all.
fn covered_journals(state: &AppState, only: Option<&[Id]>) -> Vec<(Id, Shared)> {
    let server = state.server();
    let Some(server) = server.as_ref() else {
        return Vec::new();
    };
    server
        .served()
        .iter()
        .filter(|served| only.is_none_or(|list| list.contains(&served.id)))
        .map(|served| (served.id, served.local.clone()))
        .collect()
}

#[tauri::command]
pub async fn change_passphrase(state: State<'_, AppState>, old: String, new: String) -> Reply<()> {
    let (old, new) = (Zeroizing::new(old), Zeroizing::new(new));
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    let seed = seed_store::change_passphrase(&state.home, &old, &new).map_err(|e| e.to_string())?;
    renew_soon(&state, &seed);
    Ok(())
}

/// While the seed is open anyway, renew your certs that expire soon, so
/// a device never stops working (SPEC §4.4). Never fails what you asked
/// for: a problem here is only logged.
pub fn renew_soon(state: &AppState, seed: &Seed) {
    match devices::renew_due(&state.home, seed, now_ms()) {
        Ok(renewed) if !renewed.is_empty() => reload_identities(state),
        Ok(_) => {}
        Err(error) => eprintln!("could not renew device certs: {error}"),
    }
}

/// Identity logs changed here: every journal must see the new entries, and
/// sync must offer them to peers.
pub fn reload_identities(state: &AppState) {
    let served: Vec<Shared> = state
        .server()
        .as_ref()
        .map(|server| server.served().iter().map(|s| s.local.clone()).collect())
        .unwrap_or_default();
    for shared in served {
        let Ok(mut local) = shared.lock() else {
            continue;
        };
        match local.identity_store.load_all() {
            Ok(identities) => {
                local.identities = identities;
                local.store.profile_changed();
            }
            Err(error) => eprintln!("could not reload identities: {error}"),
        }
    }
}

fn open_seed(state: &AppState, passphrase: &str) -> Reply<Seed> {
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    seed_store::unseal(&state.home, passphrase).map_err(|e| e.to_string())
}

fn open_id(state: &AppState) -> Reply<Id> {
    state
        .slot()
        .as_ref()
        .map(|opened| opened.id)
        .ok_or_else(|| "no journal is open".to_string())
}
