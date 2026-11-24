//! Starting a successor's folder (SPEC §7.3): its genesis and snapshot.
//! Its carried entries come after, like any synced entry.

use std::collections::BTreeSet;
use std::path::Path;

use journal_core::journal::{Bodies, Identities, JournalFacts, ParentKind, read_journal_facts};
use journal_core::{Id, SignedEnvelope};

use crate::error::StoreError;

use super::JournalStore;

impl JournalStore {
    /// Only the successor's own entries in `parts` are kept: its snapshot.
    pub fn create_successor(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        parts: &[SignedEnvelope],
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        if !is_successor(genesis)? {
            return Err(StoreError::NotASuccessor);
        }
        let mut bodies = Bodies::new();
        bodies.insert(Id::hash_of(genesis_body), genesis_body.to_vec());
        let mut entries = vec![genesis.clone()];
        let own = parts.iter().filter(|e| e.envelope.log == Some(genesis.id));
        entries.extend(own.cloned());
        JournalStore::create_from(dir, &entries, bodies, identities, owners)
    }
}

fn is_successor(genesis: &SignedEnvelope) -> Result<bool, StoreError> {
    match read_journal_facts(&genesis.envelope).map_err(StoreError::Journal)? {
        JournalFacts::Genesis {
            parent: Some(parent),
            ..
        } => Ok(parent.kind == ParentKind::Successor),
        _ => Ok(false),
    }
}
