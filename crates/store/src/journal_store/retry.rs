//! Judging refused entries again. An entry refused for lack of a cert may
//! only have come before its author's newer log (SPEC §14.4).

use journal_core::journal::Identities;
use journal_core::{Id, SignedEnvelope};

use super::JournalStore;
use crate::error::StoreError;
use crate::verdict::Verdict;

/// Refused entries that are in neither of the other files.
pub(super) fn only_refused(
    refused: &[SignedEnvelope],
    others: &[SignedEnvelope],
) -> Vec<SignedEnvelope> {
    let held = |id: &Id| others.iter().any(|e| e.id == *id);
    refused.iter().filter(|e| !held(&e.id)).cloned().collect()
}

impl JournalStore {
    /// Judge again after identity logs change.
    pub fn recheck(&mut self, identities: &Identities) -> Result<(), StoreError> {
        self.forget_sync_lists();
        let mut again = self.refused.clone();
        again.retain(|e| !self.knows(&e.id));
        self.checker.hold(&again);
        self.waiting.extend(again.iter().cloned());
        self.check_all(identities)?;
        let dropped_words = self.drop_removed_bodies(None)?;
        if dropped_words {
            self.check_all(identities)?;
        }
        self.settle_again(&again)?;
        self.refresh_index()?;
        if dropped_words {
            self.index.forget_old_pages()?;
        }
        Ok(())
    }

    /// Settle, with these once-refused entries judged among the rest. Ones
    /// refused again stay in the refused log; the others leave it.
    pub(super) fn settle_again(&mut self, again: &[SignedEnvelope]) -> Result<(), StoreError> {
        let ids: Vec<Id> = again.iter().map(|e| e.id).collect();
        let dropped = self.drop_extra_orphans(&ids);
        for id in &ids {
            if self.knows(id)
                && self.verdict_of(id) == Verdict::Waiting
                && let Some(entry) = self.checker.entry(id)
            {
                self.pending_file.append(entry)?;
            }
        }
        self.settle()?;
        let before = self.refused.len();
        let checker = &self.checker;
        self.refused
            .retain(|e| !checker.knows(&e.id) && !dropped.contains(&e.id));
        if self.refused.len() != before {
            self.refused_file.rewrite(&self.refused)?;
        }
        Ok(())
    }
}
