//! What entries that aren't placed build on, worked out once for all of
//! them. Walking each one's chain alone took time in step with the square
//! of how many wait, and a peer catching up can have thousands waiting.

use std::collections::{BTreeMap, BTreeSet};

use super::JournalChecker;
use crate::id::Id;

/// For one entry that isn't placed.
#[derive(Debug, Clone, Default)]
struct Reach {
    /// It builds, through entries that aren't placed, on one we don't
    /// have. Then no check could have judged it yet.
    missing: bool,
    /// Placed revocations not in its past.
    unseen: BTreeSet<Id>,
}

pub(super) struct Waiting {
    reach: BTreeMap<Id, Reach>,
}

impl Waiting {
    /// Work it out for these entries, and the unplaced ones they build on.
    pub(super) fn find(checker: &JournalChecker, from: &[Id]) -> Waiting {
        let nodes = unplaced_behind(checker, from);
        let mut reach: BTreeMap<Id, Reach> = BTreeMap::new();
        let mut placed_unseen: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
        for id in parents_first(checker, &nodes) {
            let Some(entry) = checker.entries.get(&id) else {
                continue;
            };
            let mut here = Reach::default();
            let mut unseen: Option<BTreeSet<Id>> = None;
            for parent in &entry.envelope.parents {
                let theirs = if checker.is_placed(parent) {
                    placed_unseen
                        .entry(*parent)
                        .or_insert_with(|| unseen_by_placed(checker, parent))
                        .clone()
                } else if let Some(before) = reach.get(parent) {
                    here.missing |= before.missing;
                    before.unseen.clone()
                } else {
                    here.missing = true;
                    continue;
                };
                // Seen through any parent is seen.
                unseen = Some(match unseen {
                    None => theirs,
                    Some(so_far) => so_far.intersection(&theirs).copied().collect(),
                });
            }
            here.unseen = unseen.unwrap_or_default();
            reach.insert(id, here);
        }
        Waiting { reach }
    }

    /// No check could have judged it yet. Unknown entries count as judged,
    /// so they get the careful path.
    pub(super) fn never_judged(&self, id: &Id) -> bool {
        self.reach.get(id).is_some_and(|r| r.missing)
    }

    /// Did it miss a placed revocation? None if unknown.
    pub(super) fn missed_a_revocation(&self, id: &Id) -> Option<bool> {
        self.reach.get(id).map(|r| !r.unseen.is_empty())
    }
}

/// These entries and the ones they build on, until placed ones. Only
/// entries we hold.
fn unplaced_behind(checker: &JournalChecker, from: &[Id]) -> BTreeSet<Id> {
    let mut nodes = BTreeSet::new();
    let mut todo = from.to_vec();
    while let Some(id) = todo.pop() {
        if checker.is_placed(&id) || nodes.contains(&id) {
            continue;
        }
        let Some(entry) = checker.entries.get(&id) else {
            continue;
        };
        nodes.insert(id);
        todo.extend(entry.envelope.parents.iter().copied());
    }
    nodes
}

/// The nodes, each after its parents among them. IDs are hashes, so
/// there are no loops; if there were, those entries would be left out,
/// and so be treated as unknown.
fn parents_first(checker: &JournalChecker, nodes: &BTreeSet<Id>) -> Vec<Id> {
    let mut waiting_on: BTreeMap<Id, usize> = BTreeMap::new();
    let mut children: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let mut ready = Vec::new();
    for id in nodes {
        let parents = checker
            .entries
            .get(id)
            .map(|e| e.envelope.parents.as_slice())
            .unwrap_or(&[]);
        let inside: BTreeSet<&Id> = parents.iter().filter(|p| nodes.contains(*p)).collect();
        for parent in &inside {
            children.entry(**parent).or_default().push(*id);
        }
        if inside.is_empty() {
            ready.push(*id);
        }
        waiting_on.insert(*id, inside.len());
    }
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(id) = ready.pop() {
        order.push(id);
        for child in children.get(&id).into_iter().flatten() {
            if let Some(count) = waiting_on.get_mut(child) {
                *count -= 1;
                if *count == 0 {
                    ready.push(*child);
                }
            }
        }
    }
    order
}

/// Placed revocations a placed entry hadn't seen, itself counted as seen.
fn unseen_by_placed(checker: &JournalChecker, id: &Id) -> BTreeSet<Id> {
    let state = &checker.state;
    let Some(past) = state.seen_by(id) else {
        return checker.revocations.iter().copied().collect();
    };
    checker
        .revocations
        .iter()
        .filter(|r| *r != id && !state.in_past(&past, r))
        .copied()
        .collect()
}
