//! Bodies and validity (SPEC §9.7): an entry with words is valid when its body
//! passes the rules, or when a delete covers it so nothing would be shown anyway.

use std::collections::BTreeMap;

use crate::body::check_body;
use crate::error::{EntryError, JournalError};
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::state::{BadBody, JournalState};
use crate::journal::words::{check_journal_words, edit_has_title};
use crate::signed::SignedEnvelope;

/// What is wrong with an entry's body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyFault {
    /// Not here yet, or what we have doesn't match the hash: no verdict yet.
    Missing,
    /// It matches the hash but breaks a rule: the entry is invalid.
    Bad(JournalError),
}

/// Bodies are looked up by their hash.
pub type Bodies = BTreeMap<Id, Vec<u8>>;

/// Check one entry's body. Entries with no words always pass.
pub fn body_verdict(
    state: &JournalState,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
    bodies: &Bodies,
) -> Result<(), BodyFault> {
    let Some(hash) = entry.envelope.body_hash else {
        return Ok(());
    };
    let Some(bytes) = bodies.get(&hash) else {
        return Err(BodyFault::Missing);
    };
    let body = match check_body(&entry.envelope, bytes) {
        Ok(body) => body,
        // Someone sent bytes that aren't this body. Not the author's fault.
        Err(EntryError::BodyHashMismatch | EntryError::BodyLenMismatch | EntryError::TooLarge) => {
            return Err(BodyFault::Missing);
        }
        Err(error) => return Err(BodyFault::Bad(error.into())),
    };
    check_journal_words(facts, &body).map_err(BodyFault::Bad)?;
    if let JournalFacts::ContentEdit { target } = facts
        && edit_has_title(&body)
        && matches!(
            state.accepted.get(target).map(|e| &e.facts),
            Some(JournalFacts::CommentCreate { .. })
        )
    {
        return Err(BodyFault::Bad(JournalError::TitleOnComment));
    }
    Ok(())
}

/// Why an entry's body is gone for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// By its author. Nobody keeps a copy.
    Deleted,
    /// By an admin. The author's own client keeps a copy (SPEC §9.5).
    Pruned,
}

/// Has this entry's body been removed for good? A delete or prune (directly
/// or by a sweep) removes a post or comment and all its edits; a prune
/// removes a mod action's note. Hiding is not removal: the body stays.
pub fn removal(state: &JournalState, id: &Id, all: &Past) -> Option<Removal> {
    let (deleted, pruned) = match state.accepted.get(id).map(|e| &e.facts) {
        Some(JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. }) => {
            (state.is_deleted(id, all), state.is_pruned(id, all))
        }
        Some(JournalFacts::ContentEdit { target }) => (
            state.is_deleted(id, all) || state.is_deleted(target, all),
            state.is_pruned(target, all),
        ),
        Some(_) => (false, state.is_pruned(id, all)),
        None if state.links.contains_key(id) => (false, state.is_pruned(id, all)),
        None => (false, false),
    };
    if deleted {
        Some(Removal::Deleted)
    } else if pruned {
        Some(Removal::Pruned)
    } else {
        None
    }
}

/// Would a client show nothing for this entry anyway? Removed, or a post or
/// comment (or its edit) that was ever hidden. Covering is permanent: a later
/// unhide does not undo it (SPEC §9.7).
pub fn is_covered(state: &JournalState, id: &Id, all: &Past) -> bool {
    if removal(state, id, all).is_some() {
        return true;
    }
    match state.accepted.get(id).map(|e| &e.facts) {
        Some(JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. }) => {
            state.was_hidden(id, all)
        }
        Some(JournalFacts::ContentEdit { target }) => state.was_hidden(target, all),
        _ => false,
    }
}

/// Accepted entries whose body is missing or bad and that nothing covers.
pub fn uncovered_failures(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    bodies: &Bodies,
) -> BTreeMap<Id, BodyFault> {
    let all = state.everything();
    let mut failures = BTreeMap::new();
    // Inherited entries are settled: their bodies were judged in the parent.
    for (id, accepted) in state.accepted.iter().filter(|(id, _)| state.is_own(id)) {
        let Some(entry) = entries.get(id) else {
            continue;
        };
        if let Err(fault) = body_verdict(state, entry, &accepted.facts, bodies)
            && !is_covered(state, id, &all)
        {
            failures.insert(*id, fault);
        }
    }
    failures
}

/// Record entries that failed for their body: missing ones wait, bad ones are
/// rejected.
pub fn record_failures(state: &mut JournalState, failed: &BTreeMap<Id, BodyFault>) {
    for (id, fault) in failed {
        match fault {
            BodyFault::Missing => {
                state.not_placed.push(*id);
                state.missing_bodies.push(*id);
            }
            BodyFault::Bad(_) => state.rejected.push((*id, JournalError::BadBody)),
        }
    }
    state.rejected.sort_by_key(|(id, _)| *id);
    state.not_placed.sort();
    state.missing_bodies.sort();
}

/// Every body we hold that matches its hash but breaks a rule, covered or not.
pub fn bad_body_proofs(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    facts: &BTreeMap<Id, JournalFacts>,
    bodies: &Bodies,
) -> Vec<BadBody> {
    let mut proofs = Vec::new();
    for (id, entry) in entries {
        let Some(facts) = facts.get(id) else {
            continue;
        };
        if let Err(BodyFault::Bad(reason)) = body_verdict(state, entry, facts, bodies) {
            proofs.push(BadBody {
                entry: *id,
                signer: entry.envelope.signer,
                reason,
            });
        }
    }
    proofs
}
