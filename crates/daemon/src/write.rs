//! Signing a new entry in a journal and adding it.

use std::collections::BTreeSet;

use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, JournalState};
use journal_core::limits::MAX_PARENTS;
use journal_core::{Id, SignedEnvelope};
use journal_store::Verdict;

use crate::error::DaemonError;
use crate::journals::OpenJournal;
use crate::sign::{Draft, sign_draft};

/// Sign an entry as you, add it, and return its ID. It must be accepted.
pub fn write_entry(
    open: &mut OpenJournal,
    facts: &JournalFacts,
    words: Option<Value>,
) -> Result<Id, DaemonError> {
    let my_device = open.me.device.public_key();
    let journal = open.store.id();
    let mine = last_entry_by(open.store.placed(), &my_device, &journal);
    let parents = choose_parents(open.store.state(), open.store.placed(), mine.map(|e| e.id));
    let not_before = open
        .store
        .placed()
        .iter()
        .filter(|e| parents.contains(&e.id))
        .map(|e| e.envelope.ts)
        .max()
        .unwrap_or(0);
    let draft = Draft {
        log: Some(journal),
        author: Some(open.me.id),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: mine.map_or(0, |e| e.envelope.seq + 1),
        prev: mine.map(|e| e.id),
        parents,
        words,
        not_before,
    };
    let signed = sign_draft(draft, &open.me.device)?;
    let id = signed.entry.id;
    let bodies: Vec<Vec<u8>> = signed.body.into_iter().collect();
    let batch = open
        .store
        .add_batch(&[signed.entry], &bodies, &open.identities)?;
    match batch.entries.first() {
        Some(Verdict::Accepted) => Ok(id),
        Some(Verdict::Refused(error)) => Err(DaemonError::Refused(*error)),
        _ => Err(DaemonError::NotAccepted),
    }
}

/// This device's latest entry in the journal: the end of its chain. A
/// fork's inherited entries don't count: a device starts again at 0 (SPEC §7.1).
fn last_entry_by<'a>(
    entries: &'a [SignedEnvelope],
    device: &journal_core::PublicKey,
    journal: &Id,
) -> Option<&'a SignedEnvelope> {
    let own = |e: &SignedEnvelope| e.id == *journal || e.envelope.log == Some(*journal);
    entries
        .iter()
        .filter(|e| e.envelope.signer == *device && own(e))
        .max_by_key(|e| e.envelope.seq)
}

/// The heads: placed entries nothing else points to yet. Newest first, at
/// most 16, always with our own last entry (SPEC §9.2). Never a fork's
/// inherited entries: fork entries link only to fork entries (SPEC §7.1).
pub fn choose_parents(
    state: &JournalState,
    placed: &[SignedEnvelope],
    mine: Option<Id>,
) -> Vec<Id> {
    let placed_here = |id: &Id| state.accepted.contains_key(id) || state.links.contains_key(id);
    let usable = |id: &Id| state.is_own(id) && placed_here(id);
    let pointed_at: BTreeSet<Id> = placed
        .iter()
        .flat_map(|e| e.envelope.parents.iter().copied())
        .collect();
    let mut heads: Vec<&SignedEnvelope> = placed
        .iter()
        .filter(|e| usable(&e.id) && !pointed_at.contains(&e.id))
        .collect();
    heads.sort_by(|a, b| b.envelope.ts.cmp(&a.envelope.ts).then(a.id.cmp(&b.id)));
    let mut parents: Vec<Id> = mine.into_iter().collect();
    for head in heads {
        if parents.len() == MAX_PARENTS {
            break;
        }
        if !parents.contains(&head.id) {
            parents.push(head.id);
        }
    }
    parents
}
