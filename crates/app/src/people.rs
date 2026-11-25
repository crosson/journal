//! The page's calls about people: their page, their posts, and your
//! petnames for them (SPEC §4.7, §5.4). Each one is listed in build.rs and
//! in capabilities/main.json.

use std::collections::BTreeMap;

use journal_daemon::hex::id_to_hex;
use journal_daemon::petnames::{self, PetnameError};
use journal_daemon::read::{self, PersonInfo};
use journal_daemon::sign::now_ms;
use serde::Serialize;
use tauri::State;

use crate::commands::{PostListOut, marked, parse_id};
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// Every petname you gave, by identity ID as hex.
#[tauri::command]
pub async fn petnames(state: State<'_, AppState>) -> Reply<BTreeMap<String, String>> {
    Ok(state.petnames().all().clone())
}

/// Name someone. If the name is someone else's, nothing changes and a
/// free one comes back to offer instead, like "Dave (2)".
#[tauri::command]
pub async fn set_petname(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Reply<Option<String>> {
    let id = parse_id(&id)?;
    let mut names = state.petnames();
    match names.set(&id, &name) {
        Ok(()) => {}
        Err(PetnameError::Taken { suggestion }) => return Ok(Some(suggestion)),
        Err(PetnameError::Bad) => {
            return Err("A petname needs a few letters, up to 64.".to_string());
        }
    }
    petnames::save(&state.home, &names).map_err(|e| e.to_string())?;
    Ok(None)
}

#[tauri::command]
pub async fn remove_petname(state: State<'_, AppState>, id: String) -> Reply<()> {
    let id = parse_id(&id)?;
    let mut names = state.petnames();
    names.remove(&id);
    petnames::save(&state.home, &names).map_err(|e| e.to_string())
}

/// What someone says about themself: not unique, not trusted (SPEC §5.4).
#[derive(Clone, Serialize)]
pub struct ProfileOut {
    pub display_name: Option<String>,
    pub bio: Option<String>,
}

/// Every display name and bio, and a stamp for this copy of them.
#[derive(Serialize)]
pub struct ProfilesOut {
    pub stamp: u64,
    /// None when the page already has this stamp: nothing changed.
    pub profiles: Option<BTreeMap<String, ProfileOut>>,
}

/// Every display name and bio we hold, by identity ID as hex. Reading them
/// means a file or two per person, so they are kept until a profile
/// changes; `since` is the stamp the page has, if any.
#[tauri::command]
pub async fn profiles(state: State<'_, AppState>, since: Option<u64>) -> Reply<ProfilesOut> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let read = || -> Reply<BTreeMap<String, ProfileOut>> {
        let found = local.identity_store.profiles().map_err(|e| e.to_string())?;
        Ok(found
            .into_iter()
            .map(|(id, profile)| {
                let out = ProfileOut {
                    display_name: profile.display_name,
                    bio: profile.bio,
                };
                (id_to_hex(&id), out)
            })
            .collect())
    };
    let made_for = (opened.id, local.store.profile_count());
    state.profile_cache().get(made_for, since, read)
}

/// Who someone is in the open journal.
#[tauri::command]
pub async fn person(state: State<'_, AppState>, id: String) -> Reply<PersonInfo> {
    let id = parse_id(&id)?;
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    Ok(read::person(&local.store, &id))
}

/// One page of someone's posts in the open journal, newest first.
#[tauri::command]
pub async fn posts_by(state: State<'_, AppState>, id: String, start: usize) -> Reply<PostListOut> {
    let id = parse_id(&id)?;
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let list = read::posts_by(&local.store, &id, start, now_ms()).map_err(|e| e.to_string())?;
    Ok(marked(opened, &local, list))
}
