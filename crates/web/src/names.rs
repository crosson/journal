//! The names people give themselves. Reading them means files per person,
//! so they are kept until one changes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use journal_core::Id;
use journal_sync::session::Local;

pub type Names = Arc<BTreeMap<Id, String>>;

#[derive(Default)]
struct Kept {
    /// The profile count these were read at. None before the first time.
    made_for: Option<u64>,
    names: Names,
}

/// One journal's copy of the names. Clones share it.
#[derive(Clone, Default)]
pub struct NameCache(Arc<Mutex<Kept>>);

impl NameCache {
    /// Everyone's names. If they can't be read, pages show "~names" only.
    pub fn get(&self, local: &Local) -> Names {
        let Ok(mut kept) = self.0.lock() else {
            return Names::default();
        };
        let count = local.store.profile_count();
        if kept.made_for != Some(count) {
            kept.names = read_names(local);
            kept.made_for = Some(count);
        }
        kept.names.clone()
    }
}

fn read_names(local: &Local) -> Names {
    let mut names = BTreeMap::new();
    for (id, profile) in local.identity_store.profiles().unwrap_or_default() {
        if let Some(name) = profile.display_name {
            names.insert(id, name);
        }
    }
    Arc::new(names)
}
