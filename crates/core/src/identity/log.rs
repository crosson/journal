//! Putting an identity's entries in line, in any arrival order (SPEC §4.3).

use crate::error::IdentityError;
use crate::id::Id;
use crate::identity::facts::{IdentityFacts, read_identity_facts};
use crate::identity::state::{IdentityState, LogStatus};
use crate::signed::SignedEnvelope;

/// Read one identity's log. `entries` may be in any order and may include
/// duplicates; the answer is always the same.
pub fn build_identity(
    identity: &Id,
    entries: &[SignedEnvelope],
) -> Result<IdentityState, IdentityError> {
    let mut entries: Vec<&SignedEnvelope> = entries.iter().collect();
    entries.sort_by_key(|entry| entry.id);
    entries.dedup_by_key(|entry| entry.id);

    let mut state = start_from_inception(identity, &entries)?;
    let mut later = Vec::new();
    for entry in entries {
        if entry.id == *identity {
            continue;
        }
        match read_for_log(identity, entry) {
            Ok(facts) => later.push((entry, facts)),
            Err(error) => state.rejected.push((entry.id, error)),
        }
    }
    walk_line(&mut state, later);
    Ok(state)
}

fn start_from_inception(
    identity: &Id,
    entries: &[&SignedEnvelope],
) -> Result<IdentityState, IdentityError> {
    let Some(inception) = entries.iter().find(|entry| entry.id == *identity) else {
        return Err(IdentityError::NoInception);
    };
    match read_identity_facts(&inception.envelope)? {
        IdentityFacts::Inception {
            root_pub,
            next_root_hash,
        } => Ok(IdentityState::new(inception, root_pub, next_root_hash)),
        _ => Err(IdentityError::NoInception),
    }
}

/// Checks that need only the entry and the identity ID.
fn read_for_log(identity: &Id, entry: &SignedEnvelope) -> Result<IdentityFacts, IdentityError> {
    if entry.envelope.log != Some(*identity) {
        return Err(IdentityError::WrongLog);
    }
    if entry.envelope.author != Some(*identity) {
        return Err(IdentityError::WrongAuthor);
    }
    read_identity_facts(&entry.envelope)
}

/// Follow the line one slot at a time: the next slot holds entries whose
/// `prev` is the current head. Stop at a gap, a retire, or a slot we can't settle.
fn walk_line(state: &mut IdentityState, mut waiting: Vec<(&SignedEnvelope, IdentityFacts)>) {
    while state.status == LogStatus::Open {
        let (next, rest): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .partition(|(entry, _)| entry.envelope.prev == Some(state.head));
        waiting = rest;

        let mut valid = Vec::new();
        for (entry, facts) in next {
            match check_slot(state, entry, &facts) {
                Ok(()) => valid.push((entry, facts)),
                Err(error) => state.rejected.push((entry.id, error)),
            }
        }
        if valid.is_empty() {
            break;
        }
        settle_slot(state, valid);
    }
    state.not_placed = waiting.iter().map(|(entry, _)| entry.id).collect();
    state.rejected.sort_by_key(|(id, _)| *id);
}

/// Pick the winner of a slot (SPEC §4.3). An entry signed by the pre-committed
/// next root proves the signer holds the seed, so it beats entries signed by the
/// current root, which a thief may have copied.
fn settle_slot(state: &mut IdentityState, valid: Vec<(&SignedEnvelope, IdentityFacts)>) {
    let seq = state.head_seq + 1;
    let (mut backed, plain): (Vec<_>, Vec<_>) = valid
        .into_iter()
        .partition(|(entry, _)| state.is_next_root(&entry.envelope.signer));

    if backed.is_empty() {
        match plain.len() {
            1 => {
                for (entry, facts) in plain {
                    state.apply(entry, facts);
                }
            }
            _ => {
                state.status = LogStatus::RootCopied {
                    seq,
                    ids: ids_of(&plain),
                }
            }
        }
        return;
    }
    for (entry, _) in &plain {
        state
            .rejected
            .push((entry.id, IdentityError::LostToRotation));
    }
    match backed.len() {
        1 => {
            if let Some((entry, facts)) = backed.pop() {
                state.apply(entry, facts);
            }
        }
        _ => {
            state.status = LogStatus::Disputed {
                seq,
                ids: ids_of(&backed),
            }
        }
    }
}

fn ids_of(entries: &[(&SignedEnvelope, IdentityFacts)]) -> Vec<Id> {
    entries.iter().map(|(entry, _)| entry.id).collect()
}

fn check_slot(
    state: &IdentityState,
    entry: &SignedEnvelope,
    facts: &IdentityFacts,
) -> Result<(), IdentityError> {
    if entry.envelope.seq != state.head_seq + 1 {
        return Err(IdentityError::BadSequence);
    }
    state.check_next(entry, facts)
}
