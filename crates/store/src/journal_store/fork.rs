//! Starting a fork's folder from its parent's folder (SPEC §7.1).

use std::collections::BTreeSet;
use std::path::Path;

use journal_core::journal::{Bodies, Identities, JournalFacts, fork_history, read_journal_facts};
use journal_core::{Id, SignedEnvelope};

use crate::error::StoreError;

use super::JournalStore;

impl JournalStore {
    /// Start a fork's folder: its genesis, plus a copy of everything it
    /// inherits from `parent` (entries and bodies). Our own bodies that an
    /// admin pruned in the parent come along too: the fork may want them
    /// back (SPEC §9.5).
    pub fn create_fork(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        parent: &JournalStore,
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let facts = read_journal_facts(&genesis.envelope).map_err(StoreError::Journal)?;
        let split = match facts {
            JournalFacts::Genesis {
                parent: Some(from), ..
            } if from.journal == parent.id => from.split,
            _ => return Err(StoreError::NotAFork),
        };
        let history = fork_history(&split, parent.checker.entries());
        let mut bodies = Bodies::new();
        bodies.insert(Id::hash_of(genesis_body), genesis_body.to_vec());
        for hash in history.iter().filter_map(|e| e.envelope.body_hash) {
            if let Some(bytes) = parent.body_or_kept(&hash)? {
                bodies.insert(hash, bytes);
            }
        }
        let mut entries = vec![genesis.clone()];
        entries.extend(history);
        JournalStore::create_from(dir, &entries, bodies, identities, owners)
    }

    fn body_or_kept(&self, hash: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        match self.body(hash)? {
            Some(bytes) => Ok(Some(bytes)),
            None => self.kept_body(hash),
        }
    }
}
