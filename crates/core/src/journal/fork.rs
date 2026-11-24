//! Forks (SPEC §7.1): a new journal that starts from its parent's history
//! up to the split. That history is settled: it is judged as the parent
//! would judge it with nothing after the split.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::bodies::Bodies;
use crate::journal::build::settle_at_depth;
use crate::journal::device::Identities;
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::journal::genesis::{Parent, ParentKind};
use crate::journal::knobs::Visibility;
use crate::journal::past::Past;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

/// How many forks of forks we follow. Each one is a whole journal to check,
/// and a long line of them must not wear us out.
pub const MAX_FORK_DEPTH: usize = 64;

/// The parent's state as of the split, if this journal is a fork. None for
/// a journal with no parent.
pub(crate) fn parent_state(
    journal: &Id,
    by_id: &BTreeMap<Id, &SignedEnvelope>,
    bodies: &Bodies,
    identities: &Identities,
    depth: usize,
) -> Result<Option<JournalState>, JournalError> {
    let genesis = by_id.get(journal).ok_or(JournalError::NoGenesis)?;
    let JournalFacts::Genesis {
        parent: Some(parent),
        knobs,
        ..
    } = read_journal_facts(&genesis.envelope)?
    else {
        return Ok(None);
    };
    // A successor starts from its snapshot, not its parent's history.
    if parent.kind == ParentKind::Successor {
        return Ok(None);
    }
    if depth >= MAX_FORK_DEPTH {
        return Err(JournalError::ForkTooDeep);
    }
    check_split_heads(&parent, by_id)?;
    let history = history_up_to(&parent.split, by_id);
    let settled = match settle_at_depth(&parent.journal, history, bodies, identities, depth + 1) {
        Ok(settled) => settled,
        Err(JournalError::NoGenesis) => return Err(JournalError::ParentHistoryMissing),
        Err(error) => return Err(error),
    };
    let base = settled.state;
    let private = |v: Visibility| v == Visibility::Private;
    if private(base.genesis_knobs.visibility) && !private(knobs.visibility) {
        return Err(JournalError::ForkMustBePrivate);
    }
    Ok(Some(base))
}

/// Each split head must be here, and be the parent's own entry.
fn check_split_heads(
    parent: &Parent,
    by_id: &BTreeMap<Id, &SignedEnvelope>,
) -> Result<(), JournalError> {
    for head in &parent.split {
        let Some(entry) = by_id.get(head) else {
            return Err(JournalError::ParentHistoryMissing);
        };
        let in_parent = *head == parent.journal || entry.envelope.log == Some(parent.journal);
        if !in_parent {
            return Err(JournalError::SplitOutsideParent);
        }
    }
    Ok(())
}

/// The split heads and everything they had seen, as far as we have it. A
/// fork's genesis leads on to its own parent's history.
fn history_up_to<'a>(
    split: &[Id],
    by_id: &BTreeMap<Id, &'a SignedEnvelope>,
) -> Vec<&'a SignedEnvelope> {
    let mut found: BTreeSet<Id> = BTreeSet::new();
    let mut todo: Vec<Id> = split.to_vec();
    let mut history = Vec::new();
    while let Some(id) = todo.pop() {
        if !found.insert(id) {
            continue;
        }
        let Some(entry) = by_id.get(&id) else {
            continue;
        };
        history.push(*entry);
        todo.extend(links_back(entry));
    }
    history
}

/// What an entry's history leads back to: its parents; for a fork's
/// genesis, the split; for a successor's snapshot, its carried entries. A
/// successor's genesis leads nowhere: its old history stays behind.
pub fn links_back(entry: &SignedEnvelope) -> Vec<Id> {
    let mut links = entry.envelope.parents.clone();
    match read_journal_facts(&entry.envelope) {
        Ok(JournalFacts::Genesis {
            parent: Some(older),
            ..
        }) if older.kind == ParentKind::Fork => links.extend(older.split),
        Ok(JournalFacts::Snapshot(part)) => links.extend(part.carried),
        _ => {}
    }
    links
}

/// What a fork inherits from these entries: the split heads and all they
/// had seen. A store copies these when it starts a fork.
pub fn fork_history(split: &[Id], entries: &BTreeMap<Id, SignedEnvelope>) -> Vec<SignedEnvelope> {
    let by_id: BTreeMap<Id, &SignedEnvelope> = entries.iter().map(|(id, e)| (*id, e)).collect();
    history_up_to(split, &by_id).into_iter().cloned().collect()
}

/// A fork's state before its genesis is placed: everything the parent had
/// placed, inherited and settled, with nothing of the parent's own left
/// pending. Also the genesis's past: the split and all it had seen.
pub(crate) fn fork_start(
    base: &JournalState,
    split: &[Id],
) -> Result<(JournalState, Past), JournalError> {
    let past = base.past_of(split).ok_or(JournalError::SplitNotPlaced)?;
    let mut state = base.clone();
    state.inherited = base
        .accepted
        .keys()
        .chain(base.links.keys())
        .copied()
        .collect();
    state.rejected.clear();
    state.not_placed.clear();
    state.missing_bodies.clear();
    state.bad_bodies.clear();
    state.forks.clear();
    state.settings_after.clear();
    state.needs_newer = false;
    Ok((state, past))
}
