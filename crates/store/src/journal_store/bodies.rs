//! Which bodies a journal keeps, and dropping deleted or pruned ones
//! (SPEC §9.5, §9.6, §13.7).

use std::collections::BTreeSet;

use journal_core::journal::{Bodies, Removal, removal};
use journal_core::registry::{CONTENT_DELETE, MEMBER_LEAVE, MEMBER_REVOKE, MOD_PRUNE};
use journal_core::{Id, SignedEnvelope};

use super::JournalStore;
use crate::body_store::BodyStore;
use crate::error::StoreError;

/// Entry types that can remove bodies (SPEC §9.5, §9.6).
const REMOVERS: [&str; 4] = [CONTENT_DELETE, MOD_PRUNE, MEMBER_REVOKE, MEMBER_LEAVE];

impl JournalStore {
    /// The entries naming this body, each with why it was removed (None if
    /// it wasn't).
    fn removals_of(&self, hash: &Id) -> Vec<(Id, Option<Removal>)> {
        let state = self.checker.state();
        let all = state.everything();
        self.checker
            .named_by(hash)
            .iter()
            .map(|id| (*id, removal(state, id, &all)))
            .collect()
    }

    /// Is some entry we keep still in need of this body?
    pub(super) fn body_wanted(&self, hash: &Id) -> bool {
        self.removals_of(hash).iter().any(|(_, why)| why.is_none())
    }

    /// How many accepted entries could remove bodies. When it grows, every
    /// body is looked at again.
    fn removers_count(&self) -> usize {
        let by_type = &self.checker.state().by_type;
        REMOVERS
            .iter()
            .map(|name| by_type.get(name).map_or(0, |ids| ids.len()))
            .sum()
    }

    /// Drop each body whose entries were all deleted or pruned (SPEC §9.6).
    /// Our own pruned bodies move to `kept/`. Looks at every body, or only
    /// those of `new` entries if nothing new could remove bodies. Returns
    /// true if any went.
    pub(super) fn drop_removed_bodies(&mut self, new: Option<&[Id]>) -> Result<bool, StoreError> {
        let removers = self.removers_count();
        let hashes: BTreeSet<Id> = match new {
            Some(new) if removers == self.removers_seen => new
                .iter()
                .flat_map(|id| self.checker.entry(id))
                .filter_map(|e| e.envelope.body_hash)
                .collect(),
            _ => self.checker.body_hashes().copied().collect(),
        };
        self.removers_seen = removers;
        let mut gone = Vec::new();
        for hash in hashes {
            let list = self.removals_of(&hash);
            if list.is_empty() || list.iter().any(|(_, why)| why.is_none()) {
                continue;
            }
            let is_ours = |id: &Id| {
                self.checker
                    .entry(id)
                    .and_then(|e| e.envelope.author)
                    .is_some_and(|a| self.owners.contains(&a))
            };
            let ours = list.iter().any(|(id, _)| is_ours(id));
            let ours_pruned = list
                .iter()
                .any(|(id, why)| *why == Some(Removal::Pruned) && is_ours(id));
            // `removal` already says Deleted when the author deleted it too.
            gone.push((hash, ours, ours_pruned));
        }
        let mut dropped = false;
        for (hash, ours, keep) in gone {
            if keep && let Some(bytes) = self.bodies.get(&hash) {
                self.kept_store.put(bytes)?;
            }
            // We deleted our own pruned entry: our kept copy goes too.
            if ours && !keep && self.kept_store.has(&hash) {
                self.kept_store.remove(&hash)?;
            }
            if self.bodies.remove(&hash).is_some() {
                self.body_store.remove(&hash)?;
                dropped = true;
            }
        }
        Ok(dropped)
    }
}

/// Load every body we have for these entries. A damaged one is dropped, so
/// it counts as missing and sync can bring it again.
pub(super) fn load_bodies(
    store: &BodyStore,
    entries: &[SignedEnvelope],
) -> Result<Bodies, StoreError> {
    let hashes: BTreeSet<Id> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .collect();
    let mut bodies = Bodies::new();
    for hash in hashes {
        match store.get(&hash) {
            Ok(Some(bytes)) => {
                bodies.insert(hash, bytes);
            }
            Ok(None) => {}
            Err(StoreError::BodyDamaged(_) | StoreError::BodyTooLarge) => {
                store.remove(&hash)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(bodies)
}
