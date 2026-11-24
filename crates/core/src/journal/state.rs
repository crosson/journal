//! What we know about one journal after reading its entries (SPEC §5, §6).

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::knobs::Knobs;
use crate::journal::members::AdmitInfo;
use crate::journal::past::{Lane, Past};
use crate::journal::shared_settings::SharedSettings;
use crate::journal::snapshot::SnapshotStart;
use crate::keys::PublicKey;

/// One entry that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub author: Id,
    pub facts: JournalFacts,
    /// Every entry this one had seen: its causal past, not counting itself.
    pub past: Past,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
    pub id: Id,
    pub founder: Id,
    pub genesis_admins: Vec<Id>,
    pub genesis_knobs: Knobs,
    /// Members from the start: genesis admins of this journal and of every
    /// journal it was forked from (SPEC §7.1).
    pub roots: Vec<Root>,
    /// Entries a fork inherited from its parent, or a successor's carried
    /// entries: settled, never judged here.
    pub inherited: BTreeSet<Id>,
    /// A successor's snapshot (SPEC §7.3).
    pub snapshot: Option<SnapshotStart>,
    /// Accepted entries, genesis included.
    pub accepted: BTreeMap<Id, Accepted>,
    /// Facts about each accepted `member.admit`, keyed by its entry ID.
    pub admits: BTreeMap<Id, AdmitInfo>,
    /// Who each accepted revoke or leave removed, keyed by its entry ID.
    pub removals: BTreeMap<Id, Vec<Id>>,
    /// Each accepted quorum action's digest (facts without approvals), so
    /// the same action can't be replayed later (SPEC §6.9).
    pub quorum_digests: BTreeMap<Id, Id>,
    /// Posts made while `probation_approval` was off: they count toward
    /// graduation without an approval.
    pub posts_without_approval: BTreeSet<Id>,
    /// Posts and comments by probation members that need a mod's approval
    /// before they are shown.
    pub held_when_made: BTreeSet<Id>,
    /// Entries that broke a rule, sorted by ID.
    pub rejected: Vec<(Id, JournalError)>,
    /// Entries with no verdict yet, e.g. waiting for a missing parent. Sorted.
    pub not_placed: Vec<Id>,
    /// The part of `not_placed` waiting only for a body: their envelopes
    /// passed every check. Sorted.
    pub missing_bodies: Vec<Id>,
    /// Void entries: links in the history with no effect (SPEC §9.4). Each
    /// maps to its causal past, so later entries can still find theirs.
    pub links: BTreeMap<Id, Past>,
    /// The settings each placed entry leaves for entries after it, shared
    /// while nothing changes them (see `shared_settings.rs`).
    pub settings_after: BTreeMap<Id, SharedSettings>,
    /// The lane and position of every placed entry (see `past.rs`).
    pub lanes: BTreeMap<Id, (Lane, u64)>,
    /// The last entry in each lane, by lane number.
    pub lane_ends: Vec<Id>,
    /// Signer and `seq` of every accepted entry, for device chains.
    pub signed: BTreeMap<Id, (PublicKey, u64)>,
    pub forks: Vec<ForkProof>,
    /// Bodies that match their hash but break the rules: proof that this
    /// device misbehaved (SPEC §9.7). Kept even when the entry is covered.
    pub bad_bodies: Vec<BadBody>,
    /// Accepted entries that point at each thing (see `index.rs`). Sorted.
    pub pointing_at: BTreeMap<Id, BTreeSet<Id>>,
    /// Accepted entries of each type. Sorted.
    pub by_type: BTreeMap<&'static str, BTreeSet<Id>>,
    /// Each author's accepted posts. Sorted.
    pub posts_by_author: BTreeMap<Id, BTreeSet<Id>>,
    /// Set when an entry needs a newer protocol level than this code knows.
    /// The client should go read-only for this journal (SPEC §13.5).
    pub needs_newer: bool,
}

/// A member from the start, and the genesis that made them one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Root {
    pub identity: Id,
    pub genesis: Id,
}

/// Two entries from one device with the same sequence number in this
/// journal: proof the device key is in someone else's hands (SPEC §9.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkProof {
    pub signer: PublicKey,
    pub seq: u64,
    /// Sorted.
    pub entries: Vec<Id>,
}

/// A signed envelope whose matching body breaks the rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadBody {
    pub entry: Id,
    pub signer: PublicKey,
    pub reason: JournalError,
}

impl JournalState {
    /// Is this entry the journal's own, not inherited from a parent?
    pub fn is_own(&self, id: &Id) -> bool {
        !self.inherited.contains(id)
    }

    /// Does this successor's snapshot bring this old entry along?
    pub fn is_carried(&self, id: &Id) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|start| start.carried.contains(id))
    }

    /// Did entry `a` happen before entry `b`? True if `a` is in `b`'s causal past.
    pub fn is_before(&self, a: &Id, b: &Id) -> bool {
        self.accepted
            .get(b)
            .is_some_and(|entry| self.in_past(&entry.past, a))
    }

    /// Is `id` in this past? Only placed entries can be.
    pub fn in_past(&self, past: &Past, id: &Id) -> bool {
        if let Past::Everything = past {
            return self.accepted.contains_key(id);
        }
        self.lanes
            .get(id)
            .is_some_and(|(lane, at)| past.lane_position(*lane).is_some_and(|seen| seen >= *at))
    }

    /// What a placed entry had seen, counting itself.
    pub(crate) fn seen_by(&self, id: &Id) -> Option<Past> {
        let past = match self.accepted.get(id) {
            Some(entry) => &entry.past,
            None => self.links.get(id)?,
        };
        let (lane, at) = self.lanes.get(id)?;
        Some(past.with(&[(*lane, *at)]))
    }

    /// The causal past of a new entry with these parents: the parents and all
    /// they had seen. None if a parent has not been accepted.
    /// Void entries count too: they stay as links (SPEC §9.4).
    pub fn past_of(&self, parents: &[Id]) -> Option<Past> {
        let mut past = Past::nothing();
        for (n, parent) in parents.iter().enumerate() {
            let seen = self.seen_by(parent)?;
            if n == 0 {
                past = seen;
            } else if !self.in_past(&past, parent) {
                // A parent already seen brings nothing new: pasts are closed.
                let more: Vec<(Lane, u64)> = seen.lanes().into_iter().collect();
                past = past.with(&more);
            }
        }
        Some(past)
    }

    /// A past holding every accepted entry: the journal as it is now.
    pub fn everything(&self) -> Past {
        Past::Everything
    }

    /// Give a newly placed entry its lane: the end of its device's lane if
    /// `prev` ends one, or else a new lane (SPEC §9.2 chains; see `past.rs`).
    pub(crate) fn place_in_lane(&mut self, id: Id, prev: Option<Id>, at: u64) {
        let lane = match prev.and_then(|p| self.lanes.get(&p).map(|(lane, _)| (*lane, p))) {
            Some((lane, p)) if self.lane_ends.get(lane as usize) == Some(&p) => {
                self.lane_ends[lane as usize] = id;
                lane
            }
            _ => {
                self.lane_ends.push(id);
                Lane::try_from(self.lane_ends.len() - 1).unwrap_or(Lane::MAX)
            }
        };
        self.lanes.insert(id, (lane, at));
    }

    /// Of these changes to one setting, the one that wins (SPEC §9.4): drop any
    /// change another one had seen, then lower hash wins.
    pub fn latest<T: Copy>(&self, changes: &[(Id, T)]) -> Option<T> {
        changes
            .iter()
            .filter(|(id, _)| !changes.iter().any(|(other, _)| self.is_before(id, other)))
            .min_by_key(|(id, _)| *id)
            .map(|(_, value)| *value)
    }
}
