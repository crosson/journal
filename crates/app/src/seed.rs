//! The page's calls for your seed (SPEC §4.1): first-run setup, and
//! protecting the CLI's plain seed. The seed itself never stays in the
//! app: it is sealed with your passphrase right away.

use journal_core::Seed;
use journal_core::Zeroizing;
use journal_daemon::seed_store::{self, SeedState};
use journal_daemon::{journals, me};
use tauri::State;

use crate::devices::renew_soon;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// "none" (first run), "plain" (the CLI's unprotected seed), or "sealed".
#[tauri::command]
pub async fn seed_state(state: State<'_, AppState>) -> Reply<&'static str> {
    Ok(match seed_store::seed_state(&state.home) {
        SeedState::None => "none",
        SeedState::Plain => "plain",
        SeedState::Sealed => "sealed",
    })
}

/// 24 fresh words to write down. Nothing is saved until `save_seed`.
#[tauri::command]
pub async fn new_seed_words() -> Reply<String> {
    let seed = seed_store::new_seed().map_err(|e| e.to_string())?;
    Ok(seed.to_words())
}

/// Seal these words with this passphrase as this home's seed. Only on the
/// first run: an existing seed is never replaced.
#[tauri::command]
pub async fn save_seed(state: State<'_, AppState>, words: String, passphrase: String) -> Reply<()> {
    let (words, passphrase) = (Zeroizing::new(words), Zeroizing::new(passphrase));
    if seed_store::seed_state(&state.home) != SeedState::None {
        return Err("this home already has a seed".to_string());
    }
    let seed = Seed::from_words(&Zeroizing::new(tidy_words(&words)))
        .map_err(|_| "those aren't 24 seed words; check each one".to_string())?;
    state.home.make_folders().map_err(|e| e.to_string())?;
    seed_store::seal(&state.home, &seed, &passphrase).map_err(|e| e.to_string())
}

/// Seal the CLI's plain seed with a passphrase, and remove the plain file.
#[tauri::command]
pub async fn protect_seed(state: State<'_, AppState>, passphrase: String) -> Reply<()> {
    let passphrase = Zeroizing::new(passphrase);
    seed_store::protect_plain(&state.home, &passphrase).map_err(|e| e.to_string())
}

/// Your 24 words, to back them up again. Needs your passphrase.
#[tauri::command]
pub async fn seed_words(state: State<'_, AppState>, passphrase: String) -> Reply<String> {
    let passphrase = Zeroizing::new(passphrase);
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    let seed = seed_store::unseal(&state.home, &passphrase).map_err(|e| e.to_string())?;
    renew_soon(&state, &seed);
    Ok(seed.to_words())
}

/// Forgot your passphrase: your 24 words seal the seed again with a new
/// one. They must be the seed your identities came from.
#[tauri::command]
pub async fn reset_passphrase(
    state: State<'_, AppState>,
    words: String,
    passphrase: String,
) -> Reply<()> {
    let (words, passphrase) = (Zeroizing::new(words), Zeroizing::new(passphrase));
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("there is no locked seed here to reset".to_string());
    }
    let tidy = Zeroizing::new(tidy_words(&words));
    seed_store::reset_passphrase(&state.home, &tidy, &passphrase).map_err(|e| e.to_string())
}

/// Set the name others see next to your sigil in the open journal, and a
/// short bio (SPEC §4.7). Signed with your root key, so it needs your
/// passphrase.
#[tauri::command]
pub async fn set_my_name(
    state: State<'_, AppState>,
    name: String,
    bio: String,
    passphrase: String,
) -> Reply<()> {
    let passphrase = Zeroizing::new(passphrase);
    if seed_store::seed_state(&state.home) != SeedState::Sealed {
        return Err("lock your seed with a passphrase first".to_string());
    }
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mine = journals::me_in(&state.home, &opened.id).map_err(|e| e.to_string())?;
    {
        let seed = seed_store::unseal(&state.home, &passphrase).map_err(|e| e.to_string())?;
        let bio = Some(bio.trim()).filter(|b| !b.is_empty());
        me::set_profile(&state.home, &seed, &mine, Some(&name), bio).map_err(|e| e.to_string())?;
        state.forget_profiles();
        renew_soon(&state, &seed);
    }
    // Sync tells peers each log's newest entry; it must see the new one.
    let mut local = opened.local()?;
    local.identities = local.identity_store.load_all().map_err(|e| e.to_string())?;
    local.store.profile_changed();
    Ok(())
}

/// Words as people type or paste them: any spacing, any case.
pub(crate) fn tidy_words(words: &str) -> String {
    words
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
