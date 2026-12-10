//! Checking a journal as entries arrive. A verdict depends only on an entry
//! and its past, so new entries can usually be judged on their own. When a
//! new entry could change an old verdict (a cut, a fork, a failed body that
//! might be covered), everything is checked again. Either way the answer is
//! the same as `build_journal`'s.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::bodies::{Bodies, BodyFault, body_verdict};
use crate::journal::build::{Judging, judge_in_causal_order, read_for_journal, settle_journal};
use crate::journal::cuts::{identity_cut_applies, is_revocation, voided_by};
use crate::journal::device::Identities;
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::journal::state::{BadBody, JournalState};
use crate::keys::PublicKey;
use crate::signed::SignedEnvelope;

mod behind_body;
mod waiting;

use waiting::Waiting;

#[derive(Debug, Clone)]
pub struct JournalChecker {
    journal: Id,
    entries: BTreeMap<Id, SignedEnvelope>,
    state: JournalState,
    /// Entries set aside as void; some may still wait for a parent.
    voided: BTreeSet<Id>,
    /// Entries whose body is missing or bad.
    failed: BTreeMap<Id, BodyFault>,
    /// Accepted revocations: a new entry that didn't see one may be cut.
    revocations: Vec<Id>,
    /// Device and number of every placed or forked entry, to spot forks.
    slots: BTreeMap<(PublicKey, u64), Id>,
    /// The entries naming each body, by body hash.
    by_body: BTreeMap<Id, Vec<Id>>,
    full_checks: u64,
    changes: Changes,
}

/// What changed since the last `take_changes`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    /// Everything was checked again, so anything may have changed.
    Everything,
    /// Only these entries were newly accepted; nothing else changed.
    Added(BTreeSet<Id>),
}

/// Why the quick way can't be used; everything is checked again instead.
struct NeedsFullCheck;

impl JournalChecker {
    /// Check these entries in full.
    pub fn new(
        journal: &Id,
        entries: &[SignedEnvelope],
        bodies: &Bodies,
        identities: &Identities,
    ) -> Result<JournalChecker, JournalError> {
        let entries: BTreeMap<Id, SignedEnvelope> =
            entries.iter().map(|e| (e.id, e.clone())).collect();
        let settled = settle_journal(journal, entries.values().collect(), bodies, identities)?;
        let mut checker = JournalChecker {
            journal: *journal,
            entries,
            state: settled.state,
            voided: settled.voided,
            failed: settled.failed,
            revocations: Vec::new(),
            slots: BTreeMap::new(),
            by_body: BTreeMap::new(),
            full_checks: 1,
            changes: Changes::Everything,
        };
        let all: Vec<Id> = checker.entries.keys().copied().collect();
        checker.note_bodies(&all);
        checker.note_placed();
        Ok(checker)
    }

    pub fn state(&self) -> &JournalState {
        &self.state
    }

    /// Do we hold this entry (placed, waiting, or rejected but not forgotten)?
    pub fn knows(&self, id: &Id) -> bool {
        self.entries.contains_key(id)
    }

    /// Every entry we hold, by ID.
    pub fn entries(&self) -> &BTreeMap<Id, SignedEnvelope> {
        &self.entries
    }

    /// An entry we hold.
    pub fn entry(&self, id: &Id) -> Option<&SignedEnvelope> {
        self.entries.get(id)
    }

    /// Every body hash some entry we hold names.
    pub fn body_hashes(&self) -> impl Iterator<Item = &Id> {
        self.by_body.keys()
    }

    /// The entries we hold that name this body.
    pub fn named_by(&self, hash: &Id) -> &[Id] {
        self.by_body.get(hash).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Drop entries the store threw away: rejected ones, or orphans when
    /// the pending file is full. Placed entries are never forgotten, since
    /// others build on them; nothing placed builds on these.
    pub fn forget(&mut self, ids: &BTreeSet<Id>) {
        let placed = |state: &JournalState, id: &Id| {
            state.accepted.contains_key(id) || state.links.contains_key(id)
        };
        let gone: BTreeSet<Id> = ids
            .iter()
            .filter(|id| !placed(&self.state, id) && !self.failed.contains_key(id))
            .copied()
            .collect();
        for id in &gone {
            if let Some(hash) = self.entries.remove(id).and_then(|e| e.envelope.body_hash)
                && let Some(list) = self.by_body.get_mut(&hash)
            {
                list.retain(|other| other != id);
                if list.is_empty() {
                    self.by_body.remove(&hash);
                }
            }
        }
        self.state.rejected.retain(|(id, _)| !gone.contains(id));
        self.state.not_placed.retain(|id| !gone.contains(id));
    }

    /// What changed since the last call, and start counting afresh.
    pub fn take_changes(&mut self) -> Changes {
        std::mem::replace(&mut self.changes, Changes::Added(BTreeSet::new()))
    }

    /// How many times everything was checked, counting the first.
    pub fn full_checks(&self) -> u64 {
        self.full_checks
    }

    /// Take new entries, and the hashes of bodies that just came. `bodies`
    /// holds every body we have, new ones too.
    pub fn add(
        &mut self,
        entries: &[SignedEnvelope],
        new_bodies: &[Id],
        bodies: &Bodies,
        identities: &Identities,
    ) -> Result<(), JournalError> {
        let mut fresh = Vec::new();
        for entry in entries {
            if let std::collections::btree_map::Entry::Vacant(slot) = self.entries.entry(entry.id) {
                slot.insert(entry.clone());
                fresh.push(entry.id);
            }
        }
        self.note_bodies(&fresh);
        let named: Vec<Id> = new_bodies
            .iter()
            .flat_map(|hash| self.by_body.get(hash).into_iter().flatten())
            .filter(|id| !fresh.contains(id))
            .copied()
            .collect();
        if fresh.is_empty() && named.is_empty() {
            return Ok(());
        }
        // A successor's carried entries come from older journals (SPEC §7.3).
        let journal = Some(self.journal);
        let entries = &self.entries;
        let carried = |id: &Id| entries.get(id).is_some_and(|e| e.envelope.log != journal);
        if self.state.snapshot.is_some() && fresh.iter().any(carried) {
            return self.check_all(bodies, identities);
        }
        match self.judge_new(&fresh, &named, bodies, identities) {
            Ok(judged) => self.note_added(&judged),
            Err(NeedsFullCheck) => self.check_all(bodies, identities)?,
        }
        Ok(())
    }

    fn note_added(&mut self, judged: &[Id]) {
        if let Changes::Added(added) = &mut self.changes {
            let accepted = &self.state.accepted;
            added.extend(judged.iter().filter(|id| accepted.contains_key(id)));
        }
    }

    fn note_bodies(&mut self, ids: &[Id]) {
        for id in ids {
            if let Some(hash) = self.entries.get(id).and_then(|e| e.envelope.body_hash) {
                self.by_body.entry(hash).or_default().push(*id);
            }
        }
    }

    /// Hold entries that the next full check will judge.
    pub fn hold(&mut self, entries: &[SignedEnvelope]) {
        let mut fresh = Vec::new();
        for entry in entries {
            if self.entries.insert(entry.id, entry.clone()).is_none() {
                fresh.push(entry.id);
            }
        }
        self.note_bodies(&fresh);
    }

    /// Check everything again, e.g. after identity logs change.
    pub fn check_all(
        &mut self,
        bodies: &Bodies,
        identities: &Identities,
    ) -> Result<(), JournalError> {
        let settled = settle_journal(
            &self.journal,
            self.entries.values().collect(),
            bodies,
            identities,
        )?;
        self.state = settled.state;
        self.voided = settled.voided;
        self.failed = settled.failed;
        self.full_checks += 1;
        self.changes = Changes::Everything;
        self.note_placed();
        Ok(())
    }

    /// Remember slots and revocations of everything placed. Entries set
    /// aside for their body count for forks too (SPEC §9.2).
    fn note_placed(&mut self) {
        self.slots.clear();
        self.revocations.clear();
        let state = &self.state;
        let placed: Vec<Id> = state
            .accepted
            .keys()
            .chain(state.links.keys())
            .chain(self.failed.keys())
            .filter(|id| state.is_own(id))
            .copied()
            .collect();
        for id in placed {
            // Unique here: a full check voids every clash.
            let _ = self.take_slot(&id);
        }
        for fork in &self.state.forks {
            for id in &fork.entries {
                self.slots.insert((fork.signer, fork.seq), *id);
            }
        }
        self.revocations = self
            .state
            .accepted
            .iter()
            .filter(|(_, e)| is_revocation(&e.facts))
            .map(|(id, _)| *id)
            .collect();
    }

    /// Claim this entry's device and number. Taken by another entry: a fork.
    fn take_slot(&mut self, id: &Id) -> Result<(), NeedsFullCheck> {
        let Some(entry) = self.entries.get(id) else {
            return Ok(());
        };
        let slot = (entry.envelope.signer, entry.envelope.seq);
        match self.slots.insert(slot, *id) {
            Some(other) if other != *id => Err(NeedsFullCheck),
            _ => Ok(()),
        }
    }

    /// Judge new entries, entries whose body came, and whatever waited on
    /// them. Fails if that might not match a full check.
    fn judge_new(
        &mut self,
        fresh: &[Id],
        named: &[Id],
        bodies: &Bodies,
        identities: &Identities,
    ) -> Result<Vec<Id>, NeedsFullCheck> {
        self.take_bodies(named, bodies, identities)?;
        // Everything without a verdict gets another look.
        let failed = &self.failed;
        let mut again: Vec<Id> = self
            .state
            .not_placed
            .iter()
            .filter(|id| !failed.contains_key(id))
            .copied()
            .collect();
        again.extend(fresh.iter().copied());
        again.sort();
        again.dedup();
        self.state.not_placed.retain(|id| failed.contains_key(id));

        let journal = self.journal;
        let mut waiting: Vec<(&SignedEnvelope, JournalFacts)> = Vec::new();
        for id in &again {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            match read_for_journal(&journal, entry) {
                Ok(facts) => waiting.push((entry, facts)),
                Err(JournalError::NeedsNewerProtocol) => {
                    self.state.needs_newer = true;
                    self.state.not_placed.push(*id);
                }
                Err(error) => self.state.rejected.push((*id, error)),
            }
        }
        let none = BTreeSet::new();
        let how = Judging {
            voided: &self.voided,
            set_aside: &none,
            identities,
            bodies: Some(bodies),
        };
        let new_failures = judge_in_causal_order(&mut self.state, waiting, &how);
        for (id, fault) in &new_failures {
            self.record_failure(*id, *fault);
        }
        self.failed.extend(new_failures);

        self.state.rejected.sort_by_key(|(id, _)| *id);
        self.state.not_placed.sort();
        self.state.missing_bodies.sort();
        for id in &again {
            self.check_new_entry(id, identities)?;
        }
        // After the loop above, so revocations accepted just now count.
        let waiting = Waiting::find(self, &again);
        let behind: Vec<Id> = again
            .iter()
            .filter(|id| self.may_have_been_judged(id, &waiting))
            .copied()
            .collect();
        self.check_behind_bodies(&behind, &waiting, identities)?;
        // Whether a body breaks a rule can hang on its target, so look again
        // at everything judged now, not only what just came.
        for id in again.iter().chain(named) {
            self.note_bad_body(id, bodies);
        }
        Ok(again)
    }

    /// Bodies came for these entries. One set aside for its body is judged
    /// again (a bad body there is rare, so then everything is). Any other
    /// may have been judged in a full check, maybe covered or void without
    /// its body, and its body could sway how conflicts settle (SPEC §9.4):
    /// so everything is checked again, unless it was never judged at all,
    /// or only waits behind a missing body (see `behind_body`).
    fn take_bodies(
        &mut self,
        named: &[Id],
        bodies: &Bodies,
        identities: &Identities,
    ) -> Result<(), NeedsFullCheck> {
        let waiting = Waiting::find(self, named);
        let mut behind = Vec::new();
        for id in named {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            if self.may_have_been_judged(id, &waiting) {
                behind.push(*id);
                continue;
            }
            if !self.failed.contains_key(id) {
                if !waiting.never_judged(id) {
                    return Err(NeedsFullCheck);
                }
                continue;
            }
            let facts = read_for_journal(&self.journal, entry).map_err(|_| NeedsFullCheck)?;
            if body_verdict(&self.state, entry, &facts, bodies).is_err() {
                return Err(NeedsFullCheck);
            }
            self.failed.remove(id);
            if let Ok(at) = self.state.missing_bodies.binary_search(id) {
                self.state.missing_bodies.remove(at);
            }
        }
        self.check_behind_bodies(&behind, &waiting, identities)
    }

    /// An entry left waiting on one we have but didn't place (rejected, or
    /// set aside for its body) may still have been judged in a full check's
    /// early rounds, and swayed how conflicts settled. A hide, delete, or
    /// sweep that would cover a failed entry waits behind it too.
    fn may_have_been_judged(&self, id: &Id, waiting: &Waiting) -> bool {
        let unplaced = self.state.not_placed.binary_search(id).is_ok();
        unplaced && !self.failed.contains_key(id) && !waiting.never_judged(id)
    }

    /// Accepted, or kept as a void link: later entries can build on it.
    fn is_placed(&self, id: &Id) -> bool {
        self.state.accepted.contains_key(id) || self.state.links.contains_key(id)
    }

    fn record_failure(&mut self, id: Id, fault: BodyFault) {
        match fault {
            BodyFault::Missing => {
                self.state.not_placed.push(id);
                self.state.missing_bodies.push(id);
            }
            BodyFault::Bad(_) => self.state.rejected.push((id, JournalError::BadBody)),
        }
    }

    /// A newly judged entry must not fork, cut, or be cut. One set aside for
    /// its body counts too: a full check judges it before its body, and a
    /// void entry needs no body (SPEC §9.2, §9.4).
    fn check_new_entry(&mut self, id: &Id, identities: &Identities) -> Result<(), NeedsFullCheck> {
        let accepted = self.state.accepted.contains_key(id);
        let set_aside = self.failed.contains_key(id);
        if !accepted && !set_aside {
            return Ok(());
        }
        self.take_slot(id)?;
        let Some(entry) = self.entries.get(id) else {
            return Ok(());
        };
        let facts = read_journal_facts(&entry.envelope).map_err(|_| NeedsFullCheck)?;
        let past = self
            .state
            .past_of(&entry.envelope.parents)
            .ok_or(NeedsFullCheck)?;
        let unseen = self
            .revocations
            .iter()
            .any(|r| !self.state.in_past(&past, r));
        if unseen || identity_cut_applies(&self.state, identities, entry, &facts) {
            return Err(NeedsFullCheck);
        }
        if is_revocation(&facts) {
            // It may cut an entry set aside for its body, which a full
            // check judges as if its body were there. Revocations are
            // rare, so just check everything.
            if set_aside || !self.failed.is_empty() {
                return Err(NeedsFullCheck);
            }
            let by_id: BTreeMap<Id, &SignedEnvelope> =
                self.entries.iter().map(|(id, e)| (*id, e)).collect();
            if !voided_by(&self.state, &by_id, identities, id).is_empty() {
                return Err(NeedsFullCheck);
            }
            self.revocations.push(*id);
        }
        Ok(())
    }

    /// Keep proof of a body that matches its hash but breaks the rules.
    fn note_bad_body(&mut self, id: &Id, bodies: &Bodies) {
        let Some(entry) = self.entries.get(id) else {
            return;
        };
        let Ok(facts) = read_journal_facts(&entry.envelope) else {
            return;
        };
        if let Err(BodyFault::Bad(reason)) = body_verdict(&self.state, entry, &facts, bodies) {
            let proof = BadBody {
                entry: *id,
                signer: entry.envelope.signer,
                reason,
            };
            let proofs = &mut self.state.bad_bodies;
            if let Err(at) = proofs.binary_search_by_key(id, |p| p.entry) {
                proofs.insert(at, proof);
            }
        }
    }
}
