//! Per-device chains (SPEC §9.2 step 4): each device numbers its entries in a
//! journal 0, 1, 2, … and each points back to the one before.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::past::Past;
use crate::journal::state::{ForkProof, JournalState};
use crate::keys::PublicKey;
use crate::signed::SignedEnvelope;

/// The entry's `prev` must be the same device's entry with `seq` one less,
/// and the entry must have seen it.
pub fn check_chain(
    state: &JournalState,
    entry: &SignedEnvelope,
    past: &Past,
) -> Result<(), JournalError> {
    let Some(prev) = entry.envelope.prev else {
        // `seq` 0 with no `prev`: the envelope check makes sure they agree.
        return Ok(());
    };
    if !state.is_own(&prev) {
        // A device starts again at 0 in a fork (SPEC §7.1).
        return Err(JournalError::BadChain);
    }
    if state.links.contains_key(&prev) {
        return Err(JournalError::PrevVoid);
    }
    if !state.in_past(past, &prev) {
        return Err(JournalError::PrevNotInPast);
    }
    let Some(before) = state.signed.get(&prev) else {
        return Err(JournalError::BadChain);
    };
    let same_device = before.0 == entry.envelope.signer;
    if !same_device || before.1.checked_add(1) != Some(entry.envelope.seq) {
        return Err(JournalError::BadChain);
    }
    Ok(())
}

/// Two or more entries in this journal from one device with the same `seq`.
pub fn find_forks(journal: &Id, list: &[&SignedEnvelope]) -> Vec<ForkProof> {
    let mut slots: BTreeMap<(PublicKey, u64), Vec<Id>> = BTreeMap::new();
    for entry in list {
        let in_journal = entry.id == *journal || entry.envelope.log == Some(*journal);
        if in_journal {
            let key = (entry.envelope.signer, entry.envelope.seq);
            slots.entry(key).or_default().push(entry.id);
        }
    }
    slots
        .into_iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|((signer, seq), mut entries)| {
            entries.sort();
            ForkProof {
                signer,
                seq,
                entries,
            }
        })
        .collect()
}

/// Entries a fork voids. Never the genesis: a stolen founder key must not be
/// able to kill the whole journal.
pub fn forked_entries(journal: &Id, forks: &[ForkProof]) -> BTreeSet<Id> {
    forks
        .iter()
        .flat_map(|fork| fork.entries.iter().copied())
        .filter(|id| id != journal)
        .collect()
}
