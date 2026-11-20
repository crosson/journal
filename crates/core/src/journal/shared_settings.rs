//! Sharing settings between entries, so each entry doesn't rebuild them.
//!
//! An entry's settings come only from certain entries in its past: knobs,
//! topics, admits, revokes, leaves, roles, approvals, and posts by members
//! still on probation (they can graduate them). Every other entry leaves the
//! settings as they were, so it shares the same copy. Where parents saw
//! different copies, the settings are worked out fresh: always right, just
//! slower, and rare.

use std::sync::Arc;

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;

/// Settings shared between entries, and the entry that worked them out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedSettings {
    pub settings: Arc<Settings>,
    /// The settings come from the settings-changing entries this one had
    /// seen. So if one maker saw another, its settings include the other's.
    pub made_by: Id,
}

impl JournalState {
    /// The settings a new entry sees. If one parent's settings were made by
    /// an entry that had seen the others' makers, they cover everything, so
    /// they are shared. Otherwise they are worked out fresh from `past`.
    pub(crate) fn settings_for(&self, id: Id, parents: &[Id], past: &Past) -> SharedSettings {
        let mut best: Option<&SharedSettings> = None;
        for parent in parents {
            let Some(theirs) = self.settings_after.get(parent) else {
                return self.fresh_settings(id, past);
            };
            best = match best {
                None => Some(theirs),
                Some(ours) if self.saw(ours.made_by, theirs.made_by) => Some(ours),
                Some(ours) if self.saw(theirs.made_by, ours.made_by) => Some(theirs),
                Some(_) => return self.fresh_settings(id, past),
            };
        }
        match best {
            Some(shared) => shared.clone(),
            None => self.fresh_settings(id, past),
        }
    }

    /// Remember the settings after a placed entry, for entries that build on
    /// it. `changed` says if the entry could change them (see below).
    pub(crate) fn note_settings_after(&mut self, id: Id, changed: bool, before: SharedSettings) {
        let after = match self.seen_by(&id) {
            Some(seen) if changed => SharedSettings {
                settings: Arc::new(self.settings_at(&seen)),
                made_by: id,
            },
            _ => before,
        };
        self.settings_after.insert(id, after);
    }

    fn fresh_settings(&self, id: Id, past: &Past) -> SharedSettings {
        SharedSettings {
            settings: Arc::new(self.settings_at(past)),
            made_by: id,
        }
    }

    /// Had placed entry `a` seen `b` (or is it `b`)?
    fn saw(&self, a: Id, b: Id) -> bool {
        if a == b {
            return true;
        }
        let past = match self.accepted.get(&a) {
            Some(entry) => &entry.past,
            None => match self.links.get(&a) {
                Some(past) => past,
                None => return false,
            },
        };
        self.in_past(past, &b)
    }
}

/// Could this entry change the settings that entries after it see?
pub(crate) fn changes_settings(before: &Settings, author: &Id, facts: &JournalFacts) -> bool {
    match facts {
        JournalFacts::Genesis { .. }
        | JournalFacts::Knobs(_)
        | JournalFacts::TopicCreate { .. }
        | JournalFacts::TopicUpdate { .. }
        | JournalFacts::MemberAdmit { .. }
        | JournalFacts::MemberRevoke { .. }
        | JournalFacts::MemberLeave { .. }
        | JournalFacts::RoleGrant { .. }
        | JournalFacts::RoleRevoke { .. }
        | JournalFacts::ModApprove { .. } => true,
        // A post can graduate its author, if they are still on probation.
        JournalFacts::PostCreate { .. } => before.member(author).is_some_and(|m| !m.graduated),
        _ => false,
    }
}
