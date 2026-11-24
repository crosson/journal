//! Hide, prune, and revoke sweeps (SPEC §6.2, §9.5). Mods hide; only admins
//! prune. Any mod may unhide.

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::mod_rules::require_mod;
use crate::journal::past::Past;
use crate::journal::reason::Sweep;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::registry::MEMBER_REVOKE;

pub fn check_hide(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    require_mod(settings, author)?;
    require_live_original(state, past, target)
}

/// A post or comment that isn't deleted, or a mod action (to drop its note).
pub fn check_prune(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    if !settings.is_admin(author) {
        return Err(JournalError::NotAdmin);
    }
    // A void entry has no effect, but its words may still need removing (SPEC §9.4).
    if state.links.contains_key(target) && state.in_past(past, target) {
        return Ok(());
    }
    match state.content_in(target, past) {
        Some((facts, _)) if is_mod_action(facts) => Ok(()),
        Some((
            JournalFacts::PostCreate { .. }
            | JournalFacts::CommentCreate { .. }
            | JournalFacts::ContentEdit { .. },
            _,
        )) => require_live_original(state, past, target),
        Some(_) => Err(JournalError::NothingToPrune),
        None => Err(JournalError::UnknownTarget),
    }
}

fn require_live_original(
    state: &JournalState,
    past: &Past,
    target: &Id,
) -> Result<(), JournalError> {
    match state.content_in(target, past) {
        Some((JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. }, _)) => {}
        Some((JournalFacts::ContentEdit { .. }, _)) => return Err(JournalError::NotOriginal),
        _ => return Err(JournalError::UnknownTarget),
    }
    match state.is_deleted(target, past) {
        true => Err(JournalError::Deleted),
        false => Ok(()),
    }
}

/// Entries that may carry a mod's note.
fn is_mod_action(facts: &JournalFacts) -> bool {
    matches!(
        facts,
        JournalFacts::ModApprove { .. }
            | JournalFacts::ModPin { .. }
            | JournalFacts::ModLock { .. }
            | JournalFacts::ModMove { .. }
            | JournalFacts::ModHide { .. }
            | JournalFacts::ModPrune { .. }
            | JournalFacts::MemberRevoke { .. }
            | JournalFacts::InviteRevoke { .. }
    )
}

impl JournalState {
    /// Revokes in `past` whose sweep reaches this post or comment: the author
    /// was removed by it, and the content was written before it.
    fn sweeps_of(&self, target: &Id, past: &Past) -> Vec<(Id, Sweep)> {
        let author = match self.accepted.get(target) {
            Some(entry)
                if matches!(
                    entry.facts,
                    JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. }
                ) =>
            {
                entry.author
            }
            _ => return Vec::new(),
        };
        self.of_type_in(MEMBER_REVOKE, past)
            .filter_map(|(id, e)| match e.facts {
                JournalFacts::MemberRevoke { sweep, .. } if sweep != Sweep::None => {
                    Some((id, sweep))
                }
                _ => None,
            })
            .filter(|(id, _)| {
                let removed = self.removals.get(id).is_some_and(|r| r.contains(&author));
                removed && self.is_before(target, id)
            })
            .collect()
    }

    /// Hidden now? The latest hide or unhide wins; a hide sweep counts as a hide.
    pub fn is_hidden(&self, target: &Id, past: &Past) -> bool {
        let mut changes: Vec<(Id, bool)> = self
            .pointing_in(*target, past)
            .filter_map(|(id, e)| match e.facts {
                JournalFacts::ModHide { hidden, .. } => Some((id, hidden)),
                _ => None,
            })
            .collect();
        for (id, sweep) in self.sweeps_of(target, past) {
            if sweep == Sweep::Hide {
                changes.push((id, true));
            }
        }
        self.latest(&changes).unwrap_or(false)
    }

    /// Was it ever hidden? Covering is permanent (SPEC §9.7).
    pub fn was_hidden(&self, target: &Id, past: &Past) -> bool {
        let hidden_directly = self
            .pointing_in(*target, past)
            .any(|(_, e)| matches!(e.facts, JournalFacts::ModHide { hidden: true, .. }));
        hidden_directly
            || self
                .sweeps_of(target, past)
                .iter()
                .any(|(_, sweep)| *sweep == Sweep::Hide)
    }

    /// Pruned for good, directly or by a prune sweep.
    pub fn is_pruned(&self, target: &Id, past: &Past) -> bool {
        let pruned_directly = self
            .pointing_in(*target, past)
            .any(|(_, e)| matches!(e.facts, JournalFacts::ModPrune { .. }));
        pruned_directly
            || self
                .sweeps_of(target, past)
                .iter()
                .any(|(_, sweep)| *sweep == Sweep::Prune)
    }
}
