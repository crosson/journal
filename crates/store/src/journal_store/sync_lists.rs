//! Lists every sync session asks for, kept ready between sessions. A big
//! journal has many entries, and a seed many sessions, so building them
//! each time was slow (PLAN.md 10G). The entries and bodies change only
//! through `add_batch` and `recheck`; both empty these lists, and they are
//! built again when next asked for.

use std::sync::{Arc, OnceLock};

use journal_core::Id;
use journal_core::journal::removal;

use super::JournalStore;

#[derive(Debug, Default)]
pub(super) struct SyncLists {
    items: OnceLock<Arc<[(u64, Id)]>>,
    lacking: OnceLock<Arc<[(Id, Id)]>>,
}

impl JournalStore {
    /// Every placed and waiting entry, with its claimed time, for sync:
    /// sorted by time and then hash, with no repeats.
    pub fn sync_items(&self) -> Arc<[(u64, Id)]> {
        let list = self.sync_lists.items.get_or_init(|| {
            let mut list: Vec<(u64, Id)> = self
                .placed
                .iter()
                .chain(&self.waiting)
                .map(|e| (e.envelope.ts, e.id))
                .collect();
            list.sort_unstable_by_key(sync_order);
            list.dedup_by_key(|item| sync_order(item));
            list.into()
        });
        Arc::clone(list)
    }

    /// Placed and waiting entries whose body we lack, as (entry, body
    /// hash), in no set order.
    /// - Waiting entries, not just those waiting only for a body: one that
    ///   also waits for a parent may hold up the delete that covers that
    ///   parent.
    /// - Placed entries too: a hidden post is placed without its body, but
    ///   hiding isn't removal, so the body still belongs here (SPEC §9.7).
    /// - Never deleted or pruned ones: those bodies are gone for good.
    pub fn lacking_bodies(&self) -> Arc<[(Id, Id)]> {
        let list = self.sync_lists.lacking.get_or_init(|| {
            let state = self.checker.state();
            let all = state.everything();
            let mut list = Vec::new();
            for entry in self.placed.iter().chain(&self.waiting) {
                let Some(hash) = entry.envelope.body_hash else {
                    continue;
                };
                if self.has_body(&hash) || removal(state, &entry.id, &all).is_some() {
                    continue;
                }
                list.push((entry.id, hash));
            }
            list.into()
        });
        Arc::clone(list)
    }

    /// The entries or bodies may change: build the lists again when next
    /// asked for.
    pub(super) fn forget_sync_lists(&mut self) {
        self.sync_lists = SyncLists::default();
    }
}

/// Sync's order: claimed time, then the hash part of the ID, as
/// Negentropy compares them.
fn sync_order(item: &(u64, Id)) -> (u64, [u8; 32]) {
    (item.0, *item.1.digest())
}
