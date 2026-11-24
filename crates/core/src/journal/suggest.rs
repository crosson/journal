//! What a successor's snapshot should hold (SPEC §7.2): the client's
//! suggestion. Validity never depends on it; admins may change it.

use std::collections::{BTreeMap, BTreeSet};

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::snapshot::{SnapshotMember, SnapshotPart, SnapshotPin};
use crate::journal::state::JournalState;
use crate::journal::view::{JournalView, Status};
use crate::signed::SignedEnvelope;

/// Rough CBOR sizes, high on purpose, so each part stays under 64 KB.
const PART_BUDGET: usize = 56 * 1024;
const ID_BYTES: usize = 40;
const MEMBER_BYTES: usize = 130;
const PIN_BYTES: usize = 50;

/// Every shown post active since `since` (ms) or pinned, with its shown
/// comments, their edits and moves, and every topic. Split into parts.
pub fn suggest_snapshot(
    state: &JournalState,
    view: &JournalView,
    entries: &[SignedEnvelope],
    since: u64,
) -> Vec<SnapshotPart> {
    let times: BTreeMap<Id, u64> = entries.iter().map(|e| (e.id, e.envelope.ts)).collect();
    let posts = chosen_posts(state, view, &times, since);
    let comments: BTreeSet<Id> = view
        .comments
        .iter()
        .filter(|c| c.status == Status::Shown && posts.contains(&c.post))
        .map(|c| c.id)
        .collect();
    let topics: BTreeSet<Id> = view.topics.iter().map(|t| t.id).collect();
    let carried = carried_entries(state, &posts, &comments, &topics);
    let pinned = view
        .posts
        .iter()
        .filter(|p| posts.contains(&p.id))
        .filter_map(|p| {
            p.pin.map(|position| SnapshotPin {
                post: p.id,
                position,
            })
        })
        .collect();
    split_into_parts(state.current().mods, start_members(state), pinned, carried)
}

/// Shown posts that are pinned, or that they or their shown comments, or
/// edits of either, touched since `since`. Claimed times: a guess only.
fn chosen_posts(
    state: &JournalState,
    view: &JournalView,
    times: &BTreeMap<Id, u64>,
    since: u64,
) -> BTreeSet<Id> {
    let shown: BTreeSet<Id> = view
        .posts
        .iter()
        .filter(|p| p.status == Status::Shown)
        .map(|p| p.id)
        .collect();
    let mut post_of: BTreeMap<Id, Id> = shown.iter().map(|id| (*id, *id)).collect();
    for comment in &view.comments {
        if comment.status == Status::Shown && shown.contains(&comment.post) {
            post_of.insert(comment.id, comment.post);
        }
    }
    let mut active: BTreeSet<Id> = view
        .posts
        .iter()
        .filter(|p| shown.contains(&p.id) && p.pin.is_some())
        .map(|p| p.id)
        .collect();
    for (id, entry) in &state.accepted {
        let touched = match &entry.facts {
            JournalFacts::ContentEdit { target } => post_of.get(target),
            _ => post_of.get(id),
        };
        let recent = times.get(id).is_some_and(|ts| *ts >= since);
        if let Some(post) = touched
            && recent
        {
            active.insert(*post);
        }
    }
    active
}

/// The entries to carry, oldest first.
fn carried_entries(
    state: &JournalState,
    posts: &BTreeSet<Id>,
    comments: &BTreeSet<Id>,
    topics: &BTreeSet<Id>,
) -> Vec<Id> {
    let wanted = |id: &Id, facts: &JournalFacts| match facts {
        JournalFacts::TopicCreate { .. } => topics.contains(id),
        JournalFacts::TopicUpdate { topic, .. } => topics.contains(topic),
        JournalFacts::PostCreate { .. } => posts.contains(id),
        JournalFacts::CommentCreate { .. } => comments.contains(id),
        JournalFacts::ContentEdit { target } => posts.contains(target) || comments.contains(target),
        JournalFacts::ModMove { post, .. } => posts.contains(post),
        _ => false,
    };
    let mut carried: Vec<(u64, Id)> = state
        .accepted
        .iter()
        .filter(|(id, entry)| wanted(id, &entry.facts))
        .map(|(id, entry)| (seen_count(&entry.past), *id))
        .collect();
    carried.sort();
    carried.into_iter().map(|(_, id)| id).collect()
}

/// Grows along every path: an entry has seen all its parents had seen,
/// plus them. So sorting by it puts older entries first.
fn seen_count(past: &Past) -> u64 {
    past.lanes()
        .values()
        .fold(0u64, |sum, position| sum.saturating_add(position + 1))
}

/// Everyone but the admins, who start the successor as its genesis admins.
fn start_members(state: &JournalState) -> Vec<SnapshotMember> {
    let now = state.current();
    now.members
        .iter()
        .filter(|m| !now.is_admin(&m.identity))
        .map(|m| SnapshotMember {
            identity: m.identity,
            invited_by: m.invited_by.or_else(|| {
                let invite = m.invite?;
                state.accepted.get(&invite).map(|a| a.author)
            }),
            needs: (!m.graduated).then_some(m.bar),
        })
        .collect()
}

/// Fill parts in order: mods, members, pins, then carried entries.
fn split_into_parts(
    mods: Vec<Id>,
    members: Vec<SnapshotMember>,
    pinned: Vec<SnapshotPin>,
    carried: Vec<Id>,
) -> Vec<SnapshotPart> {
    let mut parts = Parts {
        done: Vec::new(),
        current: empty_part(),
        used: 0,
    };
    for id in mods {
        parts.make_room(ID_BYTES).mods.push(id);
    }
    for member in members {
        parts.make_room(MEMBER_BYTES).members.push(member);
    }
    for pin in pinned {
        parts.make_room(PIN_BYTES).pinned.push(pin);
    }
    for id in carried {
        parts.make_room(ID_BYTES).carried.push(id);
    }
    let mut done = parts.done;
    done.push(parts.current);
    let of = u16::try_from(done.len()).unwrap_or(u16::MAX);
    for (n, part) in done.iter_mut().enumerate() {
        part.part = u16::try_from(n + 1).unwrap_or(u16::MAX);
        part.of = of;
    }
    done
}

struct Parts {
    done: Vec<SnapshotPart>,
    current: SnapshotPart,
    used: usize,
}

impl Parts {
    /// The part with room for `size` more bytes, starting a new one if full.
    fn make_room(&mut self, size: usize) -> &mut SnapshotPart {
        if self.used + size > PART_BUDGET {
            let full = std::mem::replace(&mut self.current, empty_part());
            self.done.push(full);
            self.used = 0;
        }
        self.used += size;
        &mut self.current
    }
}

fn empty_part() -> SnapshotPart {
    SnapshotPart {
        part: 0,
        of: 0,
        mods: Vec::new(),
        members: Vec::new(),
        pinned: Vec::new(),
        carried: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::cbor;
    use crate::journal::snapshot::snapshot_value;
    use crate::limits::MAX_ENTRY_BYTES;

    #[test]
    fn a_long_list_splits_into_parts_that_fit() {
        let ids: Vec<Id> = (0..5000u32)
            .map(|n| Id::hash_of(&n.to_be_bytes()))
            .collect();
        let members = ids[..300]
            .iter()
            .map(|id| SnapshotMember {
                identity: *id,
                invited_by: Some(*id),
                needs: Some(3),
            })
            .collect();
        let parts = split_into_parts(vec![ids[0]], members, Vec::new(), ids.clone());
        assert!(parts.len() > 2);
        let back: Vec<Id> = parts.iter().flat_map(|p| p.carried.clone()).collect();
        assert_eq!(back, ids, "order kept");
        for (n, part) in parts.iter().enumerate() {
            assert_eq!(
                (usize::from(part.part), part.of),
                (n + 1, parts.len() as u16)
            );
            let bytes = cbor::encode(&snapshot_value(part)).unwrap();
            assert!(
                bytes.len() < MAX_ENTRY_BYTES - 4096,
                "part {} is {}",
                n,
                bytes.len()
            );
        }
    }
}
