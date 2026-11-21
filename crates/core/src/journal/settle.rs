//! Settling conflicts (SPEC §9.4): facts beat choices, earlier choices beat
//! later ones, and nothing counts unless its own entry is in the final result.
//!
//! Each run judges in rounds: set aside what fails or is cut or forked, then
//! judge again. A run can leave a cut or fork whose cause is no longer in the
//! result. Then the latest such cause is banned and the run starts over.
//! Bans only grow, so this always stops.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::bodies::{
    Bodies, BodyFault, bad_body_proofs, record_failures, uncovered_failures,
};
use crate::journal::build::{fork_candidates, judge_envelopes, readable_facts};
use crate::journal::chain::{find_forks, forked_entries};
use crate::journal::cuts::find_cuts;
use crate::journal::device::Identities;
use crate::journal::state::{ForkProof, JournalState};
use crate::keys::PublicKey;
use crate::signed::SignedEnvelope;

/// What one build reads.
pub(crate) struct Inputs<'a> {
    pub journal: &'a Id,
    /// Sorted by ID, no repeats.
    pub list: &'a [&'a SignedEnvelope],
    pub by_id: &'a BTreeMap<Id, &'a SignedEnvelope>,
    /// A fork's parent as of the split (SPEC §7.1).
    pub base: Option<&'a JournalState>,
    pub bodies: &'a Bodies,
    pub identities: &'a Identities,
}

/// Causes that lost and must not take effect.
#[derive(Debug, Clone, Default)]
pub struct Bans {
    /// One revocation's cut of one entry.
    pub cuts: BTreeSet<(Id, Id)>,
    /// Every cut of these revocations.
    pub revocations: BTreeSet<Id>,
    /// Forks at this device and sequence number.
    pub forks: BTreeSet<(PublicKey, u64)>,
}

/// One run with some bans: the state, and what caused each void entry.
struct Run {
    state: JournalState,
    failed: BTreeMap<Id, BodyFault>,
    voided: BTreeSet<Id>,
    cuts: BTreeMap<Id, BTreeSet<Id>>,
    forks: Vec<ForkProof>,
}

/// A cause whose own entries are not all in the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Broken {
    Cut(Id),
    Fork(PublicKey, u64),
}

/// The settled journal, plus what a checker needs to judge new entries on
/// top of it: the entries set aside as void, and those whose body failed.
pub(crate) struct Settled {
    pub state: JournalState,
    pub voided: BTreeSet<Id>,
    pub failed: BTreeMap<Id, BodyFault>,
}

pub(crate) fn settle(inputs: &Inputs) -> Result<Settled, JournalError> {
    let order = causal_order(inputs.list);
    let mut bans = Bans::default();
    let mut run = run_rounds(inputs, &bans)?;
    loop {
        let found = broken(&run, &order);
        let Some(earliest) = found.iter().map(|(at, _)| *at).min() else {
            return Ok(finish(inputs, run));
        };
        let before = bans.clone();
        // A fork with an entry out of the result is no fork.
        for (_, cause) in &found {
            if let Broken::Fork(signer, seq) = cause {
                bans.forks.insert((*signer, *seq));
            }
        }
        if bans.forks == before.forks {
            bans = settle_cuts_from(inputs, bans, &run, earliest, &order)?;
        }
        if bans.cuts == before.cuts
            && bans.revocations == before.revocations
            && bans.forks == before.forks
        {
            // Can't happen, but never loop forever: drop every broken cut.
            for (_, cause) in &found {
                if let Broken::Cut(revocation) = cause {
                    bans.revocations.insert(*revocation);
                }
            }
        }
        run = run_rounds(inputs, &bans)?;
    }
}

/// Settle the revocations with cuts from place `from` on, one at a time in
/// causal order. Each keeps its cuts only if they undo nothing settled
/// before them, itself included (SPEC §9.4).
fn settle_cuts_from(
    inputs: &Inputs,
    mut bans: Bans,
    run: &Run,
    from: usize,
    order: &BTreeMap<Id, usize>,
) -> Result<Bans, JournalError> {
    let mut later: Vec<Id> = run
        .cuts
        .keys()
        .filter(|revocation| position(revocation, order) >= from)
        .copied()
        .collect();
    later.sort_by_key(|id| (position(id, order), *id));
    bans.revocations.extend(later.iter().copied());
    let mut current = run_rounds(inputs, &bans)?;
    for revocation in later {
        bans.revocations.remove(&revocation);
        let trial = run_rounds(inputs, &bans)?;
        if undoes_nothing(&current, &trial, order, revocation) {
            current = trial;
            continue;
        }
        bans.revocations.insert(revocation);
        if current.state.accepted.contains_key(&revocation) {
            // Its cuts undo something: keep only those that don't.
            bans.revocations.remove(&revocation);
            let targets = trial.cuts.get(&revocation).cloned().unwrap_or_default();
            (bans, current) =
                keep_harmless_cuts(inputs, bans, current, revocation, &targets, order)?;
        }
        // Otherwise it is out of the result even with no cuts: none count.
    }
    Ok(bans)
}

/// With its cuts (`after`), is this revocation in the result, and is
/// nothing at or before it broken that wasn't broken without them (`before`)?
fn undoes_nothing(before: &Run, after: &Run, order: &BTreeMap<Id, usize>, revocation: Id) -> bool {
    let at = position(&revocation, order);
    let broken_up_to = |run: &Run| -> BTreeSet<Broken> {
        broken(run, order)
            .into_iter()
            .filter(|(place, _)| *place <= at)
            .map(|(_, cause)| cause)
            .collect()
    };
    after.state.accepted.contains_key(&revocation)
        && broken_up_to(after).is_subset(&broken_up_to(before))
}

/// Judge, set aside what fails or is cut or forked, and judge again, until
/// nothing new turns up. Within a run these sets only grow.
fn run_rounds(inputs: &Inputs, bans: &Bans) -> Result<Run, JournalError> {
    let mut failed: BTreeMap<Id, BodyFault> = BTreeMap::new();
    let mut cuts: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    let mut voided: BTreeSet<Id> = BTreeSet::new();
    let mut forked: BTreeSet<Id> = BTreeSet::new();
    loop {
        let skip: BTreeSet<Id> = failed.keys().copied().collect();
        let state = judge_envelopes(
            inputs.journal,
            inputs.list,
            inputs.base,
            &skip,
            &voided,
            inputs.identities,
        )?;
        let new_failures = uncovered_failures(&state, inputs.by_id, inputs.bodies);
        let found = find_cuts(&state, inputs.by_id, inputs.identities, bans);
        let forks: Vec<ForkProof> = find_forks(
            inputs.journal,
            &fork_candidates(&state, inputs.list, &forked),
        )
        .into_iter()
        .filter(|fork| !bans.forks.contains(&(fork.signer, fork.seq)))
        .collect();

        let before = (failed.len(), voided.len());
        failed.extend(new_failures);
        for (revocation, targets) in found.by_revocation {
            voided.extend(targets.iter().copied());
            cuts.entry(revocation).or_default().extend(targets);
        }
        voided.extend(found.by_identity);
        let fork_entries = forked_entries(inputs.journal, &forks);
        voided.extend(fork_entries.iter().copied());
        forked.extend(fork_entries);
        if (failed.len(), voided.len()) == before {
            return Ok(Run {
                state,
                failed,
                voided,
                cuts,
                forks,
            });
        }
        // A void entry needs no body (SPEC §9.4), so its body can't fail it.
        failed.retain(|id, _| !voided.contains(id));
    }
}

/// Every broken cause, with its place in causal order.
fn broken(run: &Run, order: &BTreeMap<Id, usize>) -> Vec<(usize, Broken)> {
    let state = &run.state;
    let placed = |id: &Id| state.accepted.contains_key(id) || state.links.contains_key(id);
    let mut found = Vec::new();
    for revocation in run.cuts.keys() {
        if !state.accepted.contains_key(revocation) {
            found.push((position(revocation, order), Broken::Cut(*revocation)));
        }
    }
    for fork in &run.forks {
        if !fork.entries.iter().all(placed) {
            let at = fork.entries.iter().map(|e| position(e, order)).max();
            found.push((
                at.unwrap_or(usize::MAX),
                Broken::Fork(fork.signer, fork.seq),
            ));
        }
    }
    found
}

/// Ban all of a revocation's cuts, then bring them back one at a time in
/// causal order, keeping each one unless it undoes the revocation or
/// anything settled before it. `current` is the run with none of them.
fn keep_harmless_cuts(
    inputs: &Inputs,
    mut bans: Bans,
    mut current: Run,
    revocation: Id,
    targets: &BTreeSet<Id>,
    order: &BTreeMap<Id, usize>,
) -> Result<(Bans, Run), JournalError> {
    let mut in_order: Vec<Id> = targets.iter().copied().collect();
    in_order.sort_by_key(|id| (position(id, order), *id));
    for target in &in_order {
        bans.cuts.insert((revocation, *target));
    }
    for target in in_order {
        bans.cuts.remove(&(revocation, target));
        let trial = run_rounds(inputs, &bans)?;
        if undoes_nothing(&current, &trial, order, revocation) {
            current = trial;
        } else {
            bans.cuts.insert((revocation, target));
        }
    }
    Ok((bans, current))
}

/// Entries whose parents never came have no place; they count as last.
fn position(id: &Id, order: &BTreeMap<Id, usize>) -> usize {
    order.get(id).copied().unwrap_or(usize::MAX)
}

/// Every entry's place in causal order: parents first, and of entries ready
/// at the same time, lower hash first. Judging doesn't change it.
fn causal_order(list: &[&SignedEnvelope]) -> BTreeMap<Id, usize> {
    let known: BTreeSet<Id> = list.iter().map(|e| e.id).collect();
    let mut waiting_on: BTreeMap<Id, usize> = BTreeMap::new();
    let mut children: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    let mut ready: BTreeSet<Id> = BTreeSet::new();
    for entry in list {
        let mut parents: Vec<Id> = entry.envelope.parents.clone();
        parents.sort();
        parents.dedup();
        let mut count = 0;
        for parent in parents {
            count += 1;
            if known.contains(&parent) {
                children.entry(parent).or_default().push(entry.id);
            }
        }
        if count == 0 {
            ready.insert(entry.id);
        }
        waiting_on.insert(entry.id, count);
    }
    let mut order = BTreeMap::new();
    while let Some(id) = ready.pop_first() {
        order.insert(id, order.len());
        for child in children.get(&id).into_iter().flatten() {
            if let Some(count) = waiting_on.get_mut(child) {
                *count -= 1;
                if *count == 0 {
                    ready.insert(*child);
                }
            }
        }
    }
    order
}

/// Record failures, bad-body proofs, and forks in the final state.
fn finish(inputs: &Inputs, mut run: Run) -> Settled {
    let mut state = run.state;
    // An entry set aside for its body, but rejected or waiting anyway, is
    // just that: only one whose envelope passed waits for its body.
    let rejected: BTreeSet<Id> = state.rejected.iter().map(|(id, _)| *id).collect();
    let waiting: BTreeSet<Id> = state.not_placed.iter().copied().collect();
    run.failed
        .retain(|id, _| !rejected.contains(id) && !waiting.contains(id));
    record_failures(&mut state, &run.failed);
    let facts = readable_facts(inputs.list);
    state.bad_bodies = bad_body_proofs(&state, inputs.by_id, &facts, inputs.bodies);
    state.forks = run.forks;
    Settled {
        state,
        voided: run.voided,
        failed: run.failed,
    }
}
