//! Topics, members, and the mod log as shown.

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::reason::ReasonCode;
use crate::journal::role_facts::Role;
use crate::registry::topic_words_key;

use super::{MemberView, ModAction, Seen, TopicView};

pub(super) fn topics(seen: &Seen) -> Vec<TopicView> {
    let settings = seen.state.settings_at(&seen.all);
    settings
        .topics
        .iter()
        .map(|topic| TopicView {
            id: topic.id,
            title: topic_text(seen, &topic.id, topic_words_key::TITLE),
            description: topic_text(seen, &topic.id, topic_words_key::DESCRIPTION),
            post_rights: topic.post_rights,
            archived: topic.archived,
        })
        .collect()
}

/// The latest update that set this field, or what the topic was made with.
fn topic_text(seen: &Seen, topic: &Id, key: u64) -> String {
    let updates: Vec<Id> = seen
        .state
        .accepted
        .iter()
        .filter(|(id, accepted)| {
            matches!(&accepted.facts, JournalFacts::TopicUpdate { topic: t, .. } if t == topic)
                && seen.text(id, key).is_some()
        })
        .map(|(id, _)| *id)
        .collect();
    let from = seen.latest(&updates).unwrap_or(*topic);
    seen.text(&from, key).unwrap_or_default()
}

pub(super) fn members(seen: &Seen) -> Vec<MemberView> {
    let settings = seen.state.settings_at(&seen.all);
    settings
        .members
        .iter()
        .map(|member| {
            let role = if settings.is_admin(&member.identity) {
                Some(Role::Admin)
            } else if settings.is_mod(&member.identity) {
                Some(Role::Mod)
            } else {
                None
            };
            MemberView {
                identity: member.identity,
                role,
                probation: !member.graduated,
            }
        })
        .collect()
}

pub(super) fn mod_log(seen: &Seen) -> Vec<ModAction> {
    let mut log = Vec::new();
    for (id, accepted) in &seen.state.accepted {
        let Some((target, reason)) = mod_target(&accepted.facts) else {
            continue;
        };
        log.push(ModAction {
            id: *id,
            who: accepted.author,
            action: action_name(&accepted.facts),
            target: Some(target),
            reason,
            time: seen.time(id),
        });
    }
    log
}

/// The entry type, except undo entries say what they undo, so the log
/// never shows an unhide as a second hide.
fn action_name(facts: &JournalFacts) -> &'static str {
    match facts {
        JournalFacts::ModHide { hidden: false, .. } => "mod.unhide",
        JournalFacts::ModPin { position: None, .. } => "mod.unpin",
        JournalFacts::ModLock { locked: false, .. } => "mod.unlock",
        other => other.entry_type(),
    }
}

/// What a mod or admin action points at, and why. None if it isn't one.
fn mod_target(facts: &JournalFacts) -> Option<(Id, Option<ReasonCode>)> {
    match facts {
        JournalFacts::ModApprove { target } => Some((*target, None)),
        JournalFacts::ModPin { post, reason, .. } | JournalFacts::ModLock { post, reason, .. } => {
            Some((*post, *reason))
        }
        JournalFacts::ModMove { post, reason, .. } => Some((*post, Some(*reason))),
        JournalFacts::ModHide { target, reason, .. } => Some((*target, *reason)),
        JournalFacts::ModPrune { target, reason } => Some((*target, Some(*reason))),
        JournalFacts::MemberRevoke { target, reason, .. } => Some((*target, Some(*reason))),
        JournalFacts::RoleGrant { target, .. } => Some((*target, None)),
        JournalFacts::RoleRevoke { target, reason, .. } => Some((*target, *reason)),
        JournalFacts::InviteRevoke { invite, reason } => Some((*invite, *reason)),
        _ => None,
    }
}
