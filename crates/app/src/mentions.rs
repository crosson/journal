//! The mention picker's search (SPEC §12.1). The member list is made once
//! and kept for a minute, or until someone joins or leaves, so typing
//! stays quick in a journal with thousands of members.

use std::time::{Duration, Instant};

use journal_daemon::people_search::{Found, candidates, find_people, people_in_post};
use journal_daemon::sign::now_ms;
use tauri::State;

use crate::commands::parse_id;
use crate::state::{AppState, PeopleList};

type Reply<T> = Result<T, String>;

/// Names change rarely; a minute old is fresh enough.
const KEEP_LIST: Duration = Duration::from_secs(60);

/// Members whose names start with `query`. People in `post` come first.
#[tauri::command]
pub async fn find_members(
    state: State<'_, AppState>,
    query: String,
    post: Option<String>,
) -> Reply<Vec<Found>> {
    let post = post.as_deref().map(parse_id).transpose()?;
    let petnames = state.petnames().clone();
    let mut slot = state.slot();
    let opened = slot.as_mut().ok_or("no journal is open")?;
    let local = opened
        .local
        .lock()
        .map_err(|_| "the journal stopped working; please restart".to_string())?;
    let me = local
        .me
        .as_ref()
        .map(|m| m.identity)
        .ok_or("you have no identity here")?;
    let members = local.store.state().current().members.len();
    let stale = opened
        .people
        .as_ref()
        .is_none_or(|p| p.members != members || p.made.elapsed() > KEEP_LIST);
    if stale {
        opened.people = Some(PeopleList {
            made: Instant::now(),
            members,
            list: candidates(&local.store, &local.identity_store),
        });
    }
    let first = match post {
        Some(post) => people_in_post(&local.store, &post, now_ms()).map_err(|e| e.to_string())?,
        None => Default::default(),
    };
    let list = opened.people.as_ref().map_or(&[][..], |p| &p.list[..]);
    Ok(find_people(list, &petnames, &query, &first, &me))
}
