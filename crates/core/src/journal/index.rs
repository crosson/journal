//! Quick lookups, so rules never scan a whole past: which accepted entries
//! point at a thing, and which have a given type.

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::state::{Accepted, JournalState};

impl JournalState {
    /// Accepted entries in `past` that point at `target` (a post, comment,
    /// person, invite, or topic), in ID order.
    pub fn pointing_in<'a>(
        &'a self,
        target: Id,
        past: &'a Past,
    ) -> impl Iterator<Item = (Id, &'a Accepted)> + 'a {
        self.pointing_at
            .get(&target)
            .into_iter()
            .flatten()
            .filter(|id| self.in_past(past, id))
            .filter_map(|id| self.accepted.get(id).map(|entry| (*id, entry)))
    }

    /// Accepted entries in `past` with this type, in ID order.
    pub fn of_type_in<'a>(
        &'a self,
        entry_type: &str,
        past: &'a Past,
    ) -> impl Iterator<Item = (Id, &'a Accepted)> + 'a {
        self.by_type
            .get(entry_type)
            .into_iter()
            .flatten()
            .filter(|id| self.in_past(past, id))
            .filter_map(|id| self.accepted.get(id).map(|entry| (*id, entry)))
    }

    /// Remember a newly accepted entry in the lookups.
    pub(crate) fn index(&mut self, id: Id, author: Id, facts: &JournalFacts) {
        if let Some(target) = points_at(facts) {
            self.pointing_at.entry(target).or_default().insert(id);
        }
        self.by_type
            .entry(facts.entry_type())
            .or_default()
            .insert(id);
        if matches!(facts, JournalFacts::PostCreate { .. }) {
            self.posts_by_author.entry(author).or_default().insert(id);
        }
    }
}

/// The one thing an entry acts on, if it has one.
pub(crate) fn points_at(facts: &JournalFacts) -> Option<Id> {
    match facts {
        JournalFacts::ModApprove { target }
        | JournalFacts::MemberRevoke { target, .. }
        | JournalFacts::ContentEdit { target }
        | JournalFacts::ContentDelete { target }
        | JournalFacts::ModHide { target, .. }
        | JournalFacts::ModPrune { target, .. }
        | JournalFacts::RoleGrant { target, .. }
        | JournalFacts::RoleRevoke { target, .. } => Some(*target),
        JournalFacts::InviteRevoke { invite, .. } => Some(*invite),
        JournalFacts::StarSet { post, .. }
        | JournalFacts::CommentCreate { post }
        | JournalFacts::ModPin { post, .. }
        | JournalFacts::ModLock { post, .. }
        | JournalFacts::ModMove { post, .. } => Some(*post),
        JournalFacts::TopicUpdate { topic, .. } => Some(*topic),
        JournalFacts::QuorumApprove { proposal, .. } | JournalFacts::QuorumCancel { proposal } => {
            Some(*proposal)
        }
        JournalFacts::MemberAdmit {
            invite: Some(proof),
        } => Some(proof.invite),
        _ => None,
    }
}
