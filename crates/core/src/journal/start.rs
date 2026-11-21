//! A journal's state at its genesis, before any other entry is judged.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::device::Identities;
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::journal::fork::fork_start;
use crate::journal::genesis::ParentKind;
use crate::journal::knobs::Knobs;
use crate::journal::past::Past;
use crate::journal::shared_settings::SharedSettings;
use crate::journal::state::{Accepted, JournalState, Root};
use crate::journal::successor::successor_start;
use crate::signed::SignedEnvelope;

/// The state holding only the genesis. A fork also holds everything it
/// inherited: `base` is its parent's state as of the split (SPEC §7.1). A
/// successor also holds its carried entries and snapshot (SPEC §7.3).
pub(crate) fn start_from_genesis(
    journal: &Id,
    entries: &[&SignedEnvelope],
    base: Option<&JournalState>,
    identities: &Identities,
) -> Result<JournalState, JournalError> {
    let Some(genesis) = entries.iter().find(|entry| entry.id == *journal) else {
        return Err(JournalError::NoGenesis);
    };
    let facts = read_journal_facts(&genesis.envelope)?;
    let JournalFacts::Genesis {
        admins,
        knobs,
        parent,
    } = &facts
    else {
        return Err(JournalError::NoGenesis);
    };
    let founder = genesis.envelope.author.ok_or(JournalError::NoGenesis)?;
    if parent
        .as_ref()
        .is_some_and(|p| p.kind == ParentKind::Successor)
    {
        let empty = empty_state(*journal, founder, *knobs);
        return successor_start(empty, genesis, entries, identities);
    }
    let (mut state, past) = match (parent, base) {
        (None, _) => (empty_state(*journal, founder, *knobs), Past::nothing()),
        (Some(parent), Some(base)) => fork_start(base, &parent.split)?,
        (Some(_), None) => return Err(JournalError::ParentHistoryMissing),
    };
    state.id = *journal;
    state.founder = founder;
    state.genesis_admins = admins.clone();
    state.genesis_knobs = *knobs;
    let mut roots: Vec<Root> = admins
        .iter()
        .map(|admin| Root {
            identity: *admin,
            genesis: *journal,
        })
        .collect();
    roots.append(&mut state.roots);
    state.roots = roots;
    state
        .signed
        .insert(*journal, (genesis.envelope.signer, genesis.envelope.seq));
    state.index(*journal, founder, &facts);
    state.accepted.insert(
        *journal,
        Accepted {
            author: founder,
            facts,
            past,
        },
    );
    state.place_in_lane(*journal, None, genesis.envelope.seq);
    note_start_settings(&mut state, *journal);
    Ok(state)
}

/// The settings the journal's first entries leave, for entries after them.
pub(crate) fn note_start_settings(state: &mut JournalState, last: Id) {
    let after = state
        .seen_by(&last)
        .map(|seen| state.settings_at(&seen))
        .unwrap_or_else(|| state.settings_at(&Past::nothing()));
    state.settings_after.insert(
        last,
        SharedSettings {
            settings: Arc::new(after),
            made_by: last,
        },
    );
}

fn empty_state(journal: Id, founder: Id, knobs: Knobs) -> JournalState {
    JournalState {
        id: journal,
        founder,
        genesis_admins: Vec::new(),
        genesis_knobs: knobs,
        roots: Vec::new(),
        inherited: BTreeSet::new(),
        snapshot: None,
        accepted: BTreeMap::new(),
        admits: BTreeMap::new(),
        removals: BTreeMap::new(),
        quorum_digests: BTreeMap::new(),
        posts_without_approval: BTreeSet::new(),
        held_when_made: BTreeSet::new(),
        rejected: Vec::new(),
        not_placed: Vec::new(),
        missing_bodies: Vec::new(),
        bad_bodies: Vec::new(),
        links: BTreeMap::new(),
        signed: BTreeMap::new(),
        forks: Vec::new(),
        pointing_at: BTreeMap::new(),
        by_type: BTreeMap::new(),
        posts_by_author: BTreeMap::new(),
        settings_after: BTreeMap::new(),
        lanes: BTreeMap::new(),
        lane_ends: Vec::new(),
        needs_newer: false,
    }
}
