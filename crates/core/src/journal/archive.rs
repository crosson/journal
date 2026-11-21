//! Archiving a journal (SPEC §7.2): an admin quorum freezes it at the
//! final heads they signed. Entries outside that line are void; entries
//! that saw the archive are refused.

use crate::cbor::Value;
use crate::error::JournalError;
use crate::fields::{get_id, get_id_list, id_value};
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::has_repeats;
use crate::journal::past::Past;
use crate::journal::role_facts::{Quorum, push_quorum, read_quorum};
use crate::journal::state::JournalState;
use crate::limits::MAX_PARENTS;
use crate::registry::{JOURNAL_ARCHIVE, journal_archive_key};

/// Successor, snapshot, final heads, and the quorum (always needed).
pub fn read_archive(facts: &Value) -> Result<JournalFacts, JournalError> {
    let successor = optional_id(facts, journal_archive_key::SUCCESSOR)?;
    let snapshot = optional_id(facts, journal_archive_key::SNAPSHOT)?;
    if snapshot.is_some() && successor.is_none() {
        return Err(JournalError::SnapshotWithoutSuccessor);
    }
    let final_heads = get_id_list(facts, journal_archive_key::FINAL_HEADS)?;
    let too_many = final_heads.len() > MAX_PARENTS;
    if final_heads.is_empty() || too_many || has_repeats(&final_heads) {
        return Err(JournalError::BadFinalHeads);
    }
    let quorum = read_quorum(
        facts,
        journal_archive_key::NONCE,
        journal_archive_key::APPROVALS,
    )?
    .ok_or(JournalError::QuorumNeeded)?;
    Ok(JournalFacts::Archive {
        successor,
        snapshot,
        final_heads,
        quorum,
    })
}

fn optional_id(facts: &Value, key: u64) -> Result<Option<Id>, JournalError> {
    match facts.map_get(key) {
        Some(_) => Ok(Some(get_id(facts, key)?)),
        None => Ok(None),
    }
}

pub fn archive_value(
    successor: &Option<Id>,
    snapshot: &Option<Id>,
    final_heads: &[Id],
    quorum: &Quorum,
) -> Value {
    let mut pairs = Vec::new();
    if let Some(successor) = successor {
        pairs.push((
            Value::Uint(journal_archive_key::SUCCESSOR),
            id_value(successor),
        ));
    }
    let heads = final_heads.iter().map(id_value).collect();
    pairs.push((
        Value::Uint(journal_archive_key::FINAL_HEADS),
        Value::Array(heads),
    ));
    push_quorum(
        &mut pairs,
        journal_archive_key::NONCE,
        journal_archive_key::APPROVALS,
        &Some(quorum.clone()),
    );
    if let Some(snapshot) = snapshot {
        pairs.push((
            Value::Uint(journal_archive_key::SNAPSHOT),
            id_value(snapshot),
        ));
    }
    Value::Map(pairs)
}

/// It must have seen every final head. The quorum check, by the caller,
/// makes sure an admin wrote it.
pub fn check_archive(
    state: &JournalState,
    past: &Past,
    final_heads: &[Id],
) -> Result<(), JournalError> {
    match final_heads.iter().all(|head| state.in_past(past, head)) {
        true => Ok(()),
        false => Err(JournalError::FinalHeadsNotSeen),
    }
}

impl JournalState {
    /// Has this journal been archived, as seen from `past`? An archive a
    /// fork inherited doesn't count: the fork lives on (SPEC §7.4).
    pub fn archived_in(&self, past: &Past) -> bool {
        self.of_type_in(JOURNAL_ARCHIVE, past)
            .any(|(id, _)| self.is_own(&id))
    }

    /// The entries an archive voids: this journal's own entries outside
    /// its final heads and all they had seen. Never itself or the genesis.
    pub(crate) fn archive_cut(&self, archive: &Id, final_heads: &[Id]) -> Vec<Id> {
        let Some(line) = self.past_of(final_heads) else {
            return Vec::new();
        };
        self.accepted
            .keys()
            .filter(|id| *id != archive && **id != self.id && self.is_own(id))
            .filter(|id| !self.in_past(&line, id))
            .copied()
            .collect()
    }
}
