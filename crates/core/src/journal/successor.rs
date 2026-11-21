//! A successor's start (SPEC §7.2, §7.3): its carried entries, then its
//! genesis, then its snapshot. The snapshot is the starting state, so no
//! old history is needed.

use std::collections::BTreeMap;

use crate::error::JournalError;
use crate::id::Id;
use crate::identity::{Action, check_device};
use crate::journal::device::Identities;
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::journal::past::Past;
use crate::journal::snapshot::{SnapshotPart, SnapshotStart};
use crate::journal::start::note_start_settings;
use crate::journal::state::{Accepted, JournalState, Root};
use crate::limits::MAX_SNAPSHOT_PARTS;
use crate::registry::JOURNAL_SNAPSHOT;
use crate::signed::SignedEnvelope;

/// The successor's state before anything else is judged. `state` holds
/// nothing yet; `genesis` and its `admins` are this journal's.
pub(crate) fn successor_start(
    mut state: JournalState,
    genesis: &SignedEnvelope,
    entries: &[&SignedEnvelope],
    identities: &Identities,
) -> Result<JournalState, JournalError> {
    let parts = snapshot_parts(genesis, entries)?;
    let carried: Vec<Id> = parts
        .iter()
        .flat_map(|(_, part)| part.carried.iter().copied())
        .collect();
    if (1..carried.len()).any(|i| carried[..i].contains(&carried[i])) {
        return Err(JournalError::BadSnapshot);
    }
    let by_id: BTreeMap<Id, &SignedEnvelope> = entries.iter().map(|e| (e.id, *e)).collect();
    let mut last = None;
    for id in &carried {
        if let Some(entry) = by_id.get(id)
            && let Some((author, facts)) = carried_entry(entry, identities)
        {
            place_settled(&mut state, entry, author, facts, last);
            last = Some(*id);
        }
    }
    let seen = match last {
        Some(id) => state.seen_by(&id).unwrap_or_default(),
        None => Past::nothing(),
    };
    place_genesis(&mut state, genesis, seen)?;
    let mut before = genesis.id;
    for (entry, _) in &parts {
        let seen = state.seen_by(&before).unwrap_or_default();
        let facts = read_journal_facts(&entry.envelope)?;
        let founder = state.founder;
        place_own(&mut state, entry, founder, facts, seen);
        before = entry.id;
    }
    state.snapshot = Some(gather(&parts, before));
    note_start_settings(&mut state, before);
    Ok(state)
}

/// The parts: the founder's device's next entries after the genesis,
/// numbered 1 to `of`. Missing ones mean the snapshot isn't all here yet.
fn snapshot_parts<'a>(
    genesis: &SignedEnvelope,
    entries: &[&'a SignedEnvelope],
) -> Result<Vec<(&'a SignedEnvelope, SnapshotPart)>, JournalError> {
    let journal = genesis.id;
    let signer = genesis.envelope.signer;
    let mut parts = Vec::new();
    let mut before = journal;
    loop {
        let next: Vec<&&SignedEnvelope> = entries
            .iter()
            .filter(|e| e.envelope.log == Some(journal) && e.envelope.signer == signer)
            .filter(|e| e.envelope.prev == Some(before))
            .collect();
        let entry = match next.as_slice() {
            [] => return Err(JournalError::SnapshotMissing),
            [one] => **one,
            _ => return Err(JournalError::BadSnapshot),
        };
        let is_part = entry.envelope.entry_type == JOURNAL_SNAPSHOT
            && entry.envelope.author == genesis.envelope.author;
        let Ok(JournalFacts::Snapshot(part)) = read_journal_facts(&entry.envelope) else {
            return Err(JournalError::BadSnapshot);
        };
        let number = parts.len() + 1;
        let first_of = parts
            .first()
            .map_or(part.of, |(_, p): &(_, SnapshotPart)| p.of);
        let in_order = usize::from(part.part) == number
            && entry.envelope.seq == u64::from(part.part)
            && part.of == first_of
            && part.of <= MAX_SNAPSHOT_PARTS;
        if !is_part || !in_order {
            return Err(JournalError::BadSnapshot);
        }
        let done = part.part == part.of;
        before = entry.id;
        parts.push((entry, part));
        if done {
            return Ok(parts);
        }
    }
}

/// A carried entry, if it may come along: an old post, comment, edit,
/// topic, or move, signed by a device its author certified for its own journal.
/// It is never judged again (SPEC §7.3). The successor's own posts come
/// after its snapshot, so they can't be listed in it.
fn carried_entry(entry: &SignedEnvelope, identities: &Identities) -> Option<(Id, JournalFacts)> {
    let log = entry.envelope.log?;
    let facts = read_journal_facts(&entry.envelope).ok()?;
    let action = match facts {
        JournalFacts::PostCreate { .. } => Action::Post,
        JournalFacts::CommentCreate { .. } => Action::Comment,
        JournalFacts::ContentEdit { .. } => Action::Edit,
        JournalFacts::TopicCreate { .. }
        | JournalFacts::TopicUpdate { .. }
        | JournalFacts::ModMove { .. } => Action::Moderate,
        _ => return None,
    };
    let author = entry.envelope.author?;
    let identity = identities.get(&author)?;
    check_device(
        identity,
        &entry.envelope.signer,
        &log,
        action,
        entry.envelope.ts,
    )
    .ok()?;
    Some((author, facts))
}

/// A carried entry whose author's identity log hasn't come yet waits for
/// it, instead of being refused (SPEC §7.3).
pub(crate) fn waits_for_author(
    state: &JournalState,
    entry: &SignedEnvelope,
    identities: &Identities,
) -> bool {
    state.is_carried(&entry.id)
        && entry
            .envelope
            .author
            .is_some_and(|author| !identities.contains_key(&author))
}

/// Carried entries go in one lane, in the snapshot's order: that order
/// says which came before which.
fn place_settled(
    state: &mut JournalState,
    entry: &SignedEnvelope,
    author: Id,
    facts: JournalFacts,
    last: Option<Id>,
) {
    let seen = match last {
        Some(id) => state.seen_by(&id).unwrap_or_default(),
        None => Past::nothing(),
    };
    let at = u64::try_from(state.inherited.len()).unwrap_or(u64::MAX);
    state.index(entry.id, author, &facts);
    state.inherited.insert(entry.id);
    state.place_in_lane(entry.id, last, at);
    state.accepted.insert(
        entry.id,
        Accepted {
            author,
            facts,
            past: seen,
        },
    );
}

fn place_genesis(
    state: &mut JournalState,
    genesis: &SignedEnvelope,
    seen: Past,
) -> Result<(), JournalError> {
    let facts = read_journal_facts(&genesis.envelope)?;
    let JournalFacts::Genesis { admins, knobs, .. } = &facts else {
        return Err(JournalError::NoGenesis);
    };
    state.genesis_admins = admins.clone();
    state.genesis_knobs = *knobs;
    state.roots = admins
        .iter()
        .map(|admin| Root {
            identity: *admin,
            genesis: genesis.id,
        })
        .collect();
    let founder = state.founder;
    place_own(state, genesis, founder, facts, seen);
    Ok(())
}

/// The genesis and snapshot parts: this journal's own first entries, on
/// the founder's device chain.
fn place_own(
    state: &mut JournalState,
    entry: &SignedEnvelope,
    author: Id,
    facts: JournalFacts,
    seen: Past,
) {
    let seq = entry.envelope.seq;
    state.signed.insert(entry.id, (entry.envelope.signer, seq));
    state.index(entry.id, author, &facts);
    state.place_in_lane(entry.id, entry.envelope.prev, seq);
    state.accepted.insert(
        entry.id,
        Accepted {
            author,
            facts,
            past: seen,
        },
    );
}

/// Everything the parts say, in part order.
fn gather(parts: &[(&SignedEnvelope, SnapshotPart)], end: Id) -> SnapshotStart {
    let mut start = SnapshotStart {
        end,
        mods: Vec::new(),
        members: Vec::new(),
        pinned: Vec::new(),
        carried: Default::default(),
    };
    for (_, part) in parts {
        start.mods.extend(part.mods.iter().copied());
        start.members.extend(part.members.iter().copied());
        start.pinned.extend(part.pinned.iter().copied());
        start.carried.extend(part.carried.iter().copied());
    }
    start
}
