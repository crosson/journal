//! Rules for posts, comments, edits, stars, and deletes (SPEC §5, §9.3, §9.6).

use std::collections::BTreeSet;

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::PostRights;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;

/// Members (probation too) post in a topic that exists, isn't archived, and
/// lets them. Mods-only topics take admins for now; mods come in Step 3.5.
pub fn check_post(
    settings: &Settings,
    author: &Id,
    topic: &Id,
    body_len: u32,
) -> Result<(), JournalError> {
    require_member(settings, author)?;
    let topic = settings.topic(topic).ok_or(JournalError::UnknownTopic)?;
    if topic.archived {
        return Err(JournalError::TopicArchived);
    }
    if topic.post_rights == PostRights::Mods && !settings.is_admin(author) {
        return Err(JournalError::ModsOnlyTopic);
    }
    check_size(settings, body_len)
}

pub fn check_comment(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    post: &Id,
    body_len: u32,
) -> Result<(), JournalError> {
    require_member(settings, author)?;
    require_live_post(state, past, post)?;
    if state.is_locked(post, past) {
        return Err(JournalError::Locked);
    }
    check_size(settings, body_len)
}

/// Only the author edits, and only the original post or comment.
pub fn check_edit(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    target: &Id,
    body_len: u32,
) -> Result<(), JournalError> {
    require_member(settings, author)?;
    require_own_original(state, past, author, target)?;
    check_size(settings, body_len)
}

pub fn check_star(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    post: &Id,
) -> Result<(), JournalError> {
    require_member(settings, author)?;
    require_live_post(state, past, post)
}

pub fn check_delete(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    require_member(settings, author)?;
    require_own_original(state, past, author, target)
}

fn require_member(settings: &Settings, author: &Id) -> Result<(), JournalError> {
    match settings.is_member(author) {
        true => Ok(()),
        false => Err(JournalError::NotMember),
    }
}

fn check_size(settings: &Settings, body_len: u32) -> Result<(), JournalError> {
    match body_len <= settings.knobs.post_max_bytes {
        true => Ok(()),
        false => Err(JournalError::TooBig),
    }
}

pub fn require_live_post(
    state: &JournalState,
    past: &BTreeSet<Id>,
    post: &Id,
) -> Result<(), JournalError> {
    match state.content_in(post, past) {
        Some((JournalFacts::PostCreate { .. }, _)) => {}
        _ => return Err(JournalError::UnknownPost),
    }
    match state.is_deleted(post, past) {
        true => Err(JournalError::Deleted),
        false => Ok(()),
    }
}

fn require_own_original(
    state: &JournalState,
    past: &BTreeSet<Id>,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    let owner = match state.content_in(target, past) {
        Some((JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. }, owner)) => {
            owner
        }
        Some((JournalFacts::ContentEdit { .. }, _)) => return Err(JournalError::NotOriginal),
        _ => return Err(JournalError::UnknownTarget),
    };
    if owner != *author {
        return Err(JournalError::NotAuthor);
    }
    match state.is_deleted(target, past) {
        true => Err(JournalError::Deleted),
        false => Ok(()),
    }
}

impl JournalState {
    /// An accepted entry in `past`, with its author.
    pub fn content_in(&self, id: &Id, past: &BTreeSet<Id>) -> Option<(&JournalFacts, Id)> {
        if !past.contains(id) {
            return None;
        }
        self.accepted.get(id).map(|e| (&e.facts, e.author))
    }

    /// Deleted by its author, directly or by leaving with `delete_content`
    /// after writing it (SPEC §9.6).
    pub fn is_deleted(&self, target: &Id, past: &BTreeSet<Id>) -> bool {
        let Some(author) = self.accepted.get(target).map(|e| e.author) else {
            return false;
        };
        past.iter()
            .filter_map(|id| self.accepted.get(id).map(|e| (id, e)))
            .any(|(id, e)| match &e.facts {
                JournalFacts::ContentDelete { target: t } => t == target,
                JournalFacts::MemberLeave {
                    delete_content: true,
                    ..
                } => e.author == author && self.is_before(target, id),
                _ => false,
            })
    }

    /// Stars on a post: people whose latest star (same tiebreak as settings) is
    /// on. Stars from people still on probation don't count (SPEC §5.1).
    pub fn star_count(&self, post: &Id, past: &BTreeSet<Id>) -> usize {
        let members = self.members_at(past);
        let on_probation = |person: &Id| {
            members
                .iter()
                .any(|m| m.identity == *person && !m.graduated)
        };
        let mut people: Vec<Id> = Vec::new();
        let mut changes: Vec<(Id, Id, bool)> = Vec::new();
        for id in past {
            let Some(entry) = self.accepted.get(id) else {
                continue;
            };
            if let JournalFacts::StarSet { post: p, on } = entry.facts
                && p == *post
            {
                changes.push((*id, entry.author, on));
                if !people.contains(&entry.author) {
                    people.push(entry.author);
                }
            }
        }
        people
            .iter()
            .filter(|person| !on_probation(person))
            .filter(|person| {
                let mine: Vec<(Id, bool)> = changes
                    .iter()
                    .filter(|(_, who, _)| who == *person)
                    .map(|(id, _, on)| (*id, *on))
                    .collect();
                self.latest(&mine) == Some(true)
            })
            .count()
    }
}
