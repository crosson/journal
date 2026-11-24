//! What we still lack, in the order we want it.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use journal_core::Id;
use journal_core::journal::removal;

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
/// first by claimed time. Claimed times only set the order here.
/// - Waiting entries, not just those waiting only for a body: one that also
///   waits for a parent may hold up the delete that covers that parent.
/// - Placed entries too: a hidden post is placed without its body, but
///   hiding isn't removal, so the body still belongs here (SPEC §9.7).
/// - Never deleted or pruned ones: those bodies are gone for good.
pub(super) fn bodies_in_order(local: &Local) -> Vec<(Id, Id)> {
    let state = local.store.state();
    let all = state.everything();
    let mut list: Vec<(u8, Reverse<u64>, Id, Id)> = Vec::new();
    for entry in local.store.placed().iter().chain(local.store.waiting()) {
        let envelope = &entry.envelope;
        let Some(hash) = envelope.body_hash else {
            continue;
        };
        if local.store.has_body(&hash) || removal(state, &entry.id, &all).is_some() {
            continue;
        }
        list.push((
            rank(&envelope.entry_type),
            Reverse(envelope.ts),
            entry.id,
            hash,
        ));
    }
    list.sort();
    list.into_iter()
        .map(|(_, _, id, hash)| (id, hash))
        .collect()
}
