//! Archiving a journal (SPEC §7.2): it freezes at its newest entries, and
//! may name the successor it continues in. It always takes a quorum; with
//! one admin, that admin's own yes is enough.

use journal_core::Id;
use journal_core::journal::{JournalFacts, ParentKind, Quorum, read_journal_facts};
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::sign::random_32;
use crate::write::choose_parents;

/// Check that `next` continues `old`, and return the last part of its
/// snapshot: the exact start the admins approve.
pub fn successor_start(next: &JournalStore, old: Id) -> Result<Id, DaemonError> {
    let genesis = next
        .placed()
        .iter()
        .find(|e| e.id == next.id())
        .ok_or(DaemonError::NotASuccessor)?;
    let continues_old = matches!(
        read_journal_facts(&genesis.envelope),
        Ok(JournalFacts::Genesis { parent: Some(parent), .. })
            if parent.journal == old && parent.kind == ParentKind::Successor
    );
    let end = next.state().snapshot.as_ref().map(|s| s.end);
    match (continues_old, end) {
        (true, Some(end)) => Ok(end),
        _ => Err(DaemonError::NotASuccessor),
    }
}

/// The archive action, frozen at `old`'s newest entries, with a fresh
/// nonce and no approvals yet. `successor` is the next journal and its
/// snapshot's last part, from `successor_start`.
pub fn archive_facts(
    old: &JournalStore,
    successor: Option<(Id, Id)>,
) -> Result<JournalFacts, DaemonError> {
    let final_heads = choose_parents(old.state(), old.placed(), None);
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&random_32()?[..16]);
    Ok(JournalFacts::Archive {
        successor: successor.map(|(next, _)| next),
        snapshot: successor.map(|(_, end)| end),
        final_heads,
        quorum: Quorum {
            nonce,
            approvals: Vec::new(),
        },
    })
}
