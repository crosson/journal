//! What we still lack, in the order we want it.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use journal_core::Id;

use super::Local;

/// Identity logs we lack: authors of waiting entries and the genesis admins.
pub(super) fn needed_identities(local: &Local) -> Vec<Id> {
    let state = local.store.state();
    let mut needed: BTreeSet<Id> = local
        .store
        .waiting()
        .iter()
        .filter_map(|e| e.envelope.author)
        .collect();
    needed.extend(&state.genesis_admins);
    needed.insert(state.founder);
    needed
        .into_iter()
        .filter(|id| !local.identities.contains_key(id))
        .collect()
}

/// Which bodies come first (SPEC §14.3): everything that isn't a post,
/// comment, or edit; then posts; then comments and edits.
fn rank(entry_type: &str) -> u8 {
    match entry_type {
        "post.create" => 1,
        "comment.create" | "content.edit" => 2,
        _ => 0,
    }
}

/// Entries whose body we lack, as (entry, body hash): by rank, then newest
/// first by claimed time. Claimed times only set the order here. The store
/// keeps the list ready (`lacking_bodies`), so this sorts only those.
pub(super) fn bodies_in_order(local: &Local) -> Vec<(Id, Id)> {
    let lacking = local.store.lacking_bodies();
    let mut list: Vec<(u8, Reverse<u64>, Id, Id)> = Vec::with_capacity(lacking.len());
    for (id, hash) in lacking.iter() {
        let Some(entry) = local.store.envelope(id) else {
            continue;
        };
        let envelope = &entry.envelope;
        list.push((rank(&envelope.entry_type), Reverse(envelope.ts), *id, *hash));
    }
    list.sort();
    list.into_iter()
        .map(|(_, _, id, hash)| (id, hash))
        .collect()
}
