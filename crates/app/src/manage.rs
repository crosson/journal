//! Running the open journal: topics now; people, settings, and admins
//! come next. Core decides who may do each; these only sign.

use journal_core::journal::PostRights;
use journal_daemon::topics::{self, TopicChange};
use tauri::State;

use crate::commands::parse_id;
use crate::state::AppState;
use crate::writes::write;

type Reply<T> = Result<T, String>;

fn rights(mods_only: bool) -> PostRights {
    match mods_only {
        true => PostRights::Mods,
        false => PostRights::Members,
    }
}

#[tauri::command]
pub async fn create_topic(
    state: State<'_, AppState>,
    title: String,
    description: String,
    mods_only: bool,
) -> Reply<String> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err("give the topic a title".to_string());
    }
    write(&state, |writer| {
        topics::create_topic(writer, &title, description.trim(), rights(mods_only))
    })
}

/// Change a topic. Leave out what stays the same.
#[tauri::command]
pub async fn update_topic(
    state: State<'_, AppState>,
    topic: String,
    title: Option<String>,
    description: Option<String>,
    mods_only: Option<bool>,
    archived: Option<bool>,
) -> Reply<String> {
    let topic = parse_id(&topic)?;
    let title = title.map(|t| t.trim().to_string());
    if title.as_deref() == Some("") {
        return Err("give the topic a title".to_string());
    }
    let change = TopicChange {
        title,
        description: description.map(|d| d.trim().to_string()),
        order: None,
        post_rights: mods_only.map(rights),
        archived,
    };
    write(&state, |writer| {
        topics::update_topic(writer, &topic, &change)
    })
}

#[tauri::command]
pub async fn move_topic(state: State<'_, AppState>, topic: String, up: bool) -> Reply<()> {
    let topic = parse_id(&topic)?;
    write(&state, |writer| {
        topics::move_topic(writer, &topic, up)?;
        Ok(topic)
    })?;
    Ok(())
}
