//! Signing a new entry in a journal and adding it.

use std::collections::BTreeSet;

use journal_core::cbor::Value;
use journal_core::journal::{
    Bodies, BodyFault, Identities, JournalFacts, JournalState, body_verdict,
};
use journal_core::limits::MAX_PARENTS;
use journal_core::{Id, SecretKey, SignedEnvelope};
use journal_store::{JournalStore, Verdict};
use journal_sync::session::Local;

use crate::error::DaemonError;
use crate::journals::OpenJournal;
use crate::sign::{Draft, sign_draft};

/// What signing a new entry needs: the journal, who you are there, and
/// your device key. Both the CLI's open journal and sync's shared journal
/// can give one, so the app's writes and sync go through one lock.
pub struct Writer<'a> {
    pub store: &'a mut JournalStore,
    pub identities: &'a Identities,
    pub author: Id,
    pub device: &'a SecretKey,
}

impl OpenJournal {
    pub fn writer(&mut self) -> Writer<'_> {
        Writer {
            store: &mut self.store,
            identities: &self.identities,
            author: self.me.id,
            device: &self.me.device,
        }
    }
}

/// A writer for a journal sync holds. Only works where you are known.
pub fn writer_for(local: &mut Local) -> Result<Writer<'_>, DaemonError> {
    let me = local.me.as_ref().ok_or(DaemonError::NoIdentity)?;
    Ok(Writer {
        store: &mut local.store,
        identities: &local.identities,
        author: me.identity,
        device: &me.device,
    })
}

/// Sign an entry as you, add it, and return its ID. It must be accepted.
pub fn write_entry(
    open: &mut OpenJournal,
    facts: &JournalFacts,
    words: Option<Value>,
) -> Result<Id, DaemonError> {
    write_as(&mut open.writer(), facts, words)
}

/// Like `write_entry`, for any writer.
pub fn write_as(
    writer: &mut Writer<'_>,
    facts: &JournalFacts,
    words: Option<Value>,
) -> Result<Id, DaemonError> {
    write_at(writer, facts, words, None)
}

/// Like `write_as`, claiming this time instead of now. Only the demo tool
/// uses it, to spread fake posts over past days.
pub fn write_at(
    writer: &mut Writer<'_>,
    facts: &JournalFacts,
    words: Option<Value>,
    time: Option<u64>,
) -> Result<Id, DaemonError> {
    let my_device = writer.device.public_key();
    let journal = writer.store.id();
    let mine = last_entry_by(writer.store.placed(), &my_device, &journal);
    let parents = choose_parents(
        writer.store.state(),
        writer.store.placed(),
        mine.map(|e| e.id),
    );
    let not_before = writer
        .store
        .placed()
        .iter()
        .filter(|e| parents.contains(&e.id))
        .map(|e| e.envelope.ts)
        .max()
        .unwrap_or(0);
    let draft = Draft {
        log: Some(journal),
        author: Some(writer.author),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: mine.map_or(0, |e| e.envelope.seq + 1),
        prev: mine.map(|e| e.id),
        parents,
        words,
        not_before,
        time,
    };
    let signed = sign_draft(draft, writer.device)?;
    let id = signed.entry.id;
    refuse_bad_body(writer, &signed.entry, facts, signed.body.as_deref())?;
    let bodies: Vec<Vec<u8>> = signed.body.into_iter().collect();
    let batch = writer
        .store
        .add_batch(&[signed.entry], &bodies, writer.identities)?;
    match batch.entries.first() {
        Some(Verdict::Accepted) => Ok(id),
        Some(Verdict::Refused(error)) => Err(DaemonError::Refused(*error)),
        _ => Err(DaemonError::NotAccepted),
    }
}

/// Check the words before the entry goes in. A bad body would still leave
/// the signed entry in our chain, and every later write would fail.
fn refuse_bad_body(
    writer: &Writer<'_>,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
    body: Option<&[u8]>,
) -> Result<(), DaemonError> {
    let (Some(hash), Some(bytes)) = (entry.envelope.body_hash, body) else {
        return Ok(());
    };
    let bodies = Bodies::from([(hash, bytes.to_vec())]);
    match body_verdict(writer.store.state(), entry, facts, &bodies) {
        Err(BodyFault::Bad(error)) => Err(DaemonError::Refused(error)),
        _ => Ok(()),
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
