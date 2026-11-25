//! Personal hide and mute (SPEC §9.5): only on this computer, and nobody
//! is told.

use journal_core::display::{Sigil, sigil};
use journal_daemon::hex::id_to_hex;
use journal_daemon::{json, mutes, read};
use serde::Serialize;
use tauri::State;

use crate::commands::parse_id;
use crate::state::AppState;

type Reply<T> = Result<T, String>;

/// A post you hid, with its title if it is shown.
#[derive(Serialize)]
pub struct HiddenPost {
    pub id: String,
    pub title: String,
}

/// Someone you muted.
#[derive(Serialize)]
pub struct MutedPerson {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
}

#[derive(Serialize)]
pub struct MutesOut {
    pub people: Vec<MutedPerson>,
    /// Posts you hid in the open journal.
    pub posts: Vec<HiddenPost>,
}

/// What you muted, and what you hid in the open journal.
#[tauri::command]
pub async fn mutes(state: State<'_, AppState>) -> Reply<MutesOut> {
    let people = state
        .mutes()
        .people()
        .iter()
        .map(|id| MutedPerson {
            id: id_to_hex(id),
            name: read::name_of(id),
            sigil: sigil(id),
        })
        .collect();
    let slot = state.slot();
    let mut posts = Vec::new();
    if let Some(opened) = slot.as_ref() {
        let local = opened.local()?;
        for id in opened.settings.hidden() {
            let title = read::post(&local.store, &id)
                .map(|p| p.item.title)
                .unwrap_or_default();
            posts.push(HiddenPost {
                id: id_to_hex(&id),
                title,
            });
        }
    }
    Ok(MutesOut { people, posts })
}

/// Mute or unmute someone, in every journal here.
#[tauri::command]
pub async fn set_mute(state: State<'_, AppState>, person: String, on: bool) -> Reply<()> {
    let person = parse_id(&person)?;
    let mine = state
        .slot()
        .as_ref()
        .and_then(|o| o.local().ok()?.me.as_ref().map(|m| m.identity));
    if on && mine == Some(person) {
        return Err("you can't mute yourself".to_string());
    }
    let mut muted = state.mutes();
    muted.set(&person, on);
    mutes::save(&state.home, &muted).map_err(|e| e.to_string())
}

/// Hide a post just for yourself, or show it again.
#[tauri::command]
pub async fn set_hidden(state: State<'_, AppState>, post: String, on: bool) -> Reply<()> {
    let post = parse_id(&post)?;
    let mut slot = state.slot();
    let opened = slot.as_mut().ok_or("no journal is open")?;
    opened.settings.set_hidden(&post, on);
    opened.save_settings()
}
