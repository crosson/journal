//! Entries that wait, though a full check may have judged them.
//!
//! Mostly these wait behind an entry set aside for its body. A full
//! check's first round judges every envelope as if all bodies were there,
//! so it judges these too. In the end they just wait, as here. But while
//! judged, one could have cut, covered, or forked another entry. Checking
//! everything again to rule that out took seconds on a big journal
//! (PLAN.md 10G). Most such entries are posts, comments, edits, stars,
//! and hides that can't do any of that, so rule it out here.
//!
//! Others wait on their own, for an identity log. Those wait in every
//! round of a full check too, since logs don't change between rounds, so
//! the same rules are more than enough. Waiting because the device's last
//! entry is void can differ between rounds; `no_cut_signers` catches it.

use std::collections::{BTreeMap, BTreeSet};

use super::waiting::Waiting;
use super::{JournalChecker, NeedsFullCheck};
use crate::id::Id;
use crate::journal::cuts::{identity_cut_applies, is_revocation};
use crate::journal::device::Identities;
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::keys::PublicKey;

impl JournalChecker {
    /// These wait, aren't set aside, and may have been judged in a full
    /// check's first round. Fails if that could have changed anything.
    pub(super) fn check_behind_bodies(
        &self,
        behind: &[Id],
        waiting: &Waiting,
        identities: &Identities,
    ) -> Result<(), NeedsFullCheck> {
        if behind.is_empty() {
            return Ok(());
        }
        self.nothing_rejected_behind(behind)?;
        self.no_cut_signers(behind)?;
        let set_aside = self.set_aside_kinds()?;
        let rejected = self.rejected_slots();
        let mut slots = BTreeMap::new();
        for id in behind {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            let facts = read_journal_facts(&entry.envelope).map_err(|_| NeedsFullCheck)?;
            if !set_aside.changes_nothing_else(&facts) {
                return Err(NeedsFullCheck);
            }
            // A fork with a placed entry, a rejected one (it may have
            // passed in the first round), or another one waiting here.
            let slot = (entry.envelope.signer, entry.envelope.seq);
            let taken = self.slots.get(&slot).is_some_and(|other| other != id);
            if taken || rejected.contains(&slot) || slots.insert(slot, *id).is_some() {
                return Err(NeedsFullCheck);
            }
            let missed = waiting.missed_a_revocation(id).unwrap_or(true);
            if missed || identity_cut_applies(&self.state, identities, entry, &facts) {
                return Err(NeedsFullCheck);
            }
        }
        Ok(())
    }

    /// Device and number of each entry rejected for its envelope.
    fn rejected_slots(&self) -> BTreeSet<(PublicKey, u64)> {
        self.state
            .rejected
            .iter()
            .filter(|(id, _)| !self.failed.contains_key(id))
            .filter_map(|(id, _)| self.entries.get(id))
            .map(|e| (e.envelope.signer, e.envelope.seq))
            .collect()
    }

    /// What the entries set aside for their body are. A revocation among
    /// them is judged in the first round too, and may cut what waits
    /// here: rare, so then check all.
    fn set_aside_kinds(&self) -> Result<SetAside, NeedsFullCheck> {
        let mut edited = BTreeSet::new();
        for id in self.failed.keys() {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            let facts = read_journal_facts(&entry.envelope).map_err(|_| NeedsFullCheck)?;
            if is_revocation(&facts) {
                return Err(NeedsFullCheck);
            }
            if let JournalFacts::ContentEdit { target } = facts {
                edited.insert(target);
            }
        }
        Ok(SetAside {
            entries: self.failed.keys().copied().collect(),
            edited,
        })
    }

    /// An entry rejected now may have passed in the first round, before a
    /// cut. Then what waits behind it was judged there in ways today's
    /// state can't show.
    fn nothing_rejected_behind(&self, waiting: &[Id]) -> Result<(), NeedsFullCheck> {
        let rejected: BTreeSet<Id> = self
            .state
            .rejected
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !self.failed.contains_key(id))
            .collect();
        if rejected.is_empty() {
            return Ok(());
        }
        let mut todo = waiting.to_vec();
        let mut seen = BTreeSet::new();
        while let Some(next) = todo.pop() {
            if self.is_placed(&next) || !seen.insert(next) {
                continue;
            }
            if rejected.contains(&next) {
                return Err(NeedsFullCheck);
            }
            if let Some(entry) = self.entries.get(&next) {
                todo.extend(entry.envelope.parents.iter().copied());
            }
        }
        Ok(())
    }

    /// A device with a void entry: whether the entry before is void can
    /// differ between rounds, and so can the verdict. Rare, so check all.
    fn no_cut_signers(&self, waiting: &[Id]) -> Result<(), NeedsFullCheck> {
        let cut: BTreeSet<PublicKey> = self
            .voided
            .iter()
            .filter_map(|id| self.entries.get(id))
            .map(|e| e.envelope.signer)
            .collect();
        let touched = waiting
            .iter()
            .filter_map(|id| self.entries.get(id))
            .any(|e| cut.contains(&e.envelope.signer));
        if touched {
            return Err(NeedsFullCheck);
        }
        Ok(())
    }
}

/// Entries set aside for their body, and the posts and comments with
/// an edit set aside.
struct SetAside {
    entries: BTreeSet<Id>,
    edited: BTreeSet<Id>,
}

impl SetAside {
    /// Does this entry act only on itself? Posts, comments, edits, and
    /// stars do. A hide or delete covers its target and the target's
    /// edits, so it's fine unless one of those is set aside: covered, it
    /// would need no body. Anything else gets a full check.
    fn changes_nothing_else(&self, facts: &JournalFacts) -> bool {
        match facts {
            JournalFacts::PostCreate { .. }
            | JournalFacts::CommentCreate { .. }
            | JournalFacts::ContentEdit { .. }
            | JournalFacts::StarSet { .. } => true,
            JournalFacts::ModHide { target, .. } | JournalFacts::ContentDelete { target } => {
                !self.entries.contains(target) && !self.edited.contains(target)
            }
            _ => false,
        }
    }
}
