//! Which bodies a journal keeps, and dropping deleted or pruned ones
//! (SPEC §9.5, §9.6, §13.7).

use std::collections::{BTreeMap, BTreeSet};

use journal_core::journal::{Bodies, Removal, removal};
use journal_core::{Id, SignedEnvelope};

use super::JournalStore;
use crate::body_store::BodyStore;
use crate::error::StoreError;

impl JournalStore {
    /// Why each entry naming a body was removed (None if it wasn't), by hash.
    fn removals_by_body(&self) -> BTreeMap<Id, Vec<(&SignedEnvelope, Option<Removal>)>> {
        let all: BTreeSet<Id> = self.state.accepted.keys().copied().collect();
        let mut by_hash: BTreeMap<Id, Vec<_>> = BTreeMap::new();
        for entry in self.placed.iter().chain(&self.waiting) {
            if let Some(hash) = entry.envelope.body_hash {
                let why = removal(&self.state, &entry.id, &all);
                by_hash.entry(hash).or_default().push((entry, why));
            }
        }
        by_hash
    }

    /// Is some entry we keep still in need of this body?
    pub(super) fn body_wanted(&self, hash: &Id) -> bool {
        self.removals_by_body()
            .get(hash)
            .is_some_and(|list| list.iter().any(|(_, why)| why.is_none()))
    }

    /// Drop each body whose entries were all deleted or pruned (SPEC §9.6).
    /// Our own pruned bodies move to `kept/`. Returns true if any went.
    pub(super) fn drop_removed_bodies(&mut self) -> Result<bool, StoreError> {
        let mut gone = Vec::new();
        for (hash, list) in self.removals_by_body() {
            if list.iter().any(|(_, why)| why.is_none()) {
                continue;
            }
            let is_ours = |entry: &SignedEnvelope| {
                entry
                    .envelope
                    .author
                    .is_some_and(|a| self.owners.contains(&a))
            };
            let ours = list.iter().any(|(entry, _)| is_ours(entry));
            let ours_pruned = list
                .iter()
                .any(|(entry, why)| *why == Some(Removal::Pruned) && is_ours(entry));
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
