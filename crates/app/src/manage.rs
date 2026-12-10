//! Running the open journal: topics, people, and settings; admins come
//! next. Core decides who may do each; these only sign.

use journal_core::journal::{Admission, Images, KnobChanges, PostRights, Role, Sweep};
use journal_daemon::knobs;
use journal_daemon::roles;
use journal_daemon::topics::{self, TopicChange};
use tauri::State;

use crate::commands::parse_id;
use crate::state::AppState;
use crate::writes::{parse_reason, write};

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

#[tauri::command]
pub async fn grant_mod(state: State<'_, AppState>, target: String) -> Reply<String> {
    let target = parse_id(&target)?;
    write(&state, |writer| roles::grant_mod(writer, &target))
}

#[tauri::command]
pub async fn remove_mod(
    state: State<'_, AppState>,
    target: String,
    reason: String,
) -> Reply<String> {
    let target = parse_id(&target)?;
    let reason = parse_reason(&reason)?;
    write(&state, |writer| roles::remove_mod(writer, &target, reason))
}

/// Give up your own role: "mod" or "admin".
#[tauri::command]
pub async fn step_down(state: State<'_, AppState>, role: String) -> Reply<String> {
    let role = match role.as_str() {
        "mod" => Role::Mod,
        "admin" => Role::Admin,
        _ => return Err("that is not a role".to_string()),
    };
    write(&state, |writer| roles::step_down(writer, role))
}

/// Remove a member. `sweep` is "none", "hide", or "prune".
#[tauri::command]
pub async fn revoke_member(
    state: State<'_, AppState>,
    target: String,
    reason: String,
    sweep: String,
    branch: bool,
) -> Reply<String> {
    let target = parse_id(&target)?;
    let reason = parse_reason(&reason)?;
    let sweep = Sweep::from_name(&sweep).map_err(|_| "pick what to do with their posts")?;
    write(&state, |writer| {
        roles::revoke_member(writer, &target, reason, sweep, branch)
    })
}

/// Change the journal's settings. Leave out what stays the same.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn change_settings(
    state: State<'_, AppState>,
    admission: Option<String>,
    invite_quota: Option<u16>,
    probation_posts: Option<u16>,
    probation_approval: Option<bool>,
    post_max_bytes: Option<u32>,
    archive_warn_bytes: Option<u64>,
    images: Option<String>,
) -> Reply<String> {
    let admission = admission
        .as_deref()
        .map(Admission::from_name)
        .transpose()
        .map_err(|_| "pick how people get in")?;
    let images = images
        .as_deref()
        .map(Images::from_name)
        .transpose()
        .map_err(|_| "pick whether images are off or click-to-load")?;
    let changes = KnobChanges {
        protocol: None,
        admission,
        invite_quota,
        probation_posts,
        probation_approval,
        post_max_bytes,
        archive_warn_bytes,
        images,
    };
    write(&state, |writer| knobs::change_knobs(writer, changes))
}
