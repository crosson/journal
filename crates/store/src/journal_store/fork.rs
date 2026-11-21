//! Starting a fork's folder (SPEC §7.1): its genesis plus a copy of what
//! it inherits, from the parent's folder here or from a peer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use journal_core::journal::{Bodies, Identities, JournalFacts, fork_history, read_journal_facts};
use journal_core::{Id, SignedEnvelope};

use crate::error::StoreError;

use super::JournalStore;

impl JournalStore {
    /// Start a fork's folder from the parent's folder here. Our own bodies
    /// that an admin pruned in the parent come along too: the fork may want
    /// them back (SPEC §9.5).
    pub fn create_fork(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        parent: &JournalStore,
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let (parent_id, split) = split_of(genesis)?;
        if parent_id != parent.id {
            return Err(StoreError::NotAFork);
        }
        let history = fork_history(&split, parent.checker.entries());
        let mut bodies = Vec::new();
        for hash in history.iter().filter_map(|e| e.envelope.body_hash) {
            bodies.extend(parent.body_or_kept(&hash)?);
        }
        let parts = ForkParts {
            genesis,
            genesis_body,
            history,
            bodies: &bodies,
        };
        JournalStore::create_fork_with(dir, parts, identities, owners)
    }

    /// Start a fork's folder from a history a peer sent, for a newcomer
    /// with no copy of the parent. Only what the split had seen is kept;
    /// everything is checked like any synced entry.
    pub fn create_fork_from(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        history: &[SignedEnvelope],
        bodies: &[Vec<u8>],
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let (_, split) = split_of(genesis)?;
        let given: BTreeMap<Id, SignedEnvelope> =
            history.iter().map(|e| (e.id, e.clone())).collect();
        let parts = ForkParts {
            genesis,
            genesis_body,
            history: fork_history(&split, &given),
            bodies,
        };
        JournalStore::create_fork_with(dir, parts, identities, owners)
    }

    fn create_fork_with(
        dir: &Path,
        parts: ForkParts,
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let named: BTreeSet<Id> = parts
            .history
            .iter()
            .filter_map(|e| e.envelope.body_hash)
            .collect();
        let mut bodies = Bodies::new();
        bodies.insert(Id::hash_of(parts.genesis_body), parts.genesis_body.to_vec());
        for bytes in parts.bodies {
            let hash = Id::hash_of(bytes);
            if named.contains(&hash) {
                bodies.insert(hash, bytes.clone());
            }
        }
        let mut entries = vec![parts.genesis.clone()];
        entries.extend(parts.history);
        JournalStore::create_from(dir, &entries, bodies, identities, owners)
    }

    fn body_or_kept(&self, hash: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        match self.body(hash)? {
            Some(bytes) => Ok(Some(bytes)),
            None => self.kept_body(hash),
        }
    }
}

/// A fork's genesis and what it inherits.
struct ForkParts<'a> {
    genesis: &'a SignedEnvelope,
    genesis_body: &'a [u8],
    history: Vec<SignedEnvelope>,
    bodies: &'a [Vec<u8>],
}

/// The journal a fork came from, and its split.
fn split_of(genesis: &SignedEnvelope) -> Result<(Id, Vec<Id>), StoreError> {
    match read_journal_facts(&genesis.envelope).map_err(StoreError::Journal)? {
        JournalFacts::Genesis {
            parent: Some(parent),
            ..
        } => Ok((parent.journal, parent.split)),
        _ => Err(StoreError::NotAFork),
    }
}
