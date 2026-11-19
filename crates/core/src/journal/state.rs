//! What we know about one journal after reading its entries (SPEC §5, §6).

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::knobs::Knobs;
use crate::journal::members::AdmitInfo;
use crate::keys::PublicKey;

/// One entry that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub author: Id,
    pub facts: JournalFacts,
    /// Every entry this one had seen: its causal past, not counting itself.
    pub past: BTreeSet<Id>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
    pub id: Id,
    pub founder: Id,
    pub genesis_admins: Vec<Id>,
    pub genesis_knobs: Knobs,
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
    pub links: BTreeMap<Id, BTreeSet<Id>>,
    /// Signer and `seq` of every accepted entry, for device chains.
    pub signed: BTreeMap<Id, (PublicKey, u64)>,
    pub forks: Vec<ForkProof>,
    /// Bodies that match their hash but break the rules: proof that this
    /// device misbehaved (SPEC §9.7). Kept even when the entry is covered.
    pub bad_bodies: Vec<BadBody>,
    /// Set when an entry needs a newer protocol level than this code knows.
    /// The client should go read-only for this journal (SPEC §13.5).
    pub needs_newer: bool,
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
    /// Did entry `a` happen before entry `b`? True if `a` is in `b`'s causal past.
    pub fn is_before(&self, a: &Id, b: &Id) -> bool {
        self.accepted
            .get(b)
            .is_some_and(|entry| entry.past.contains(a))
    }

    /// The causal past of a new entry with these parents: the parents and all
    /// they had seen. None if a parent has not been accepted.
    /// Void entries count too: they stay as links (SPEC §9.4).
    pub fn past_of(&self, parents: &[Id]) -> Option<BTreeSet<Id>> {
        let mut past = BTreeSet::new();
        for parent in parents {
            let parent_past = match self.accepted.get(parent) {
                Some(entry) => &entry.past,
                None => self.links.get(parent)?,
            };
            past.insert(*parent);
            past.extend(parent_past.iter().copied());
        }
        Some(past)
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
