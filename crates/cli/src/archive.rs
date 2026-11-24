//! Archiving a journal (SPEC §7.2). It takes an admin quorum; the CLI
//! offers it only when your own approval is enough, as in a journal with
//! one admin. The app will gather approvals from the others.

use journal_core::Id;
use journal_core::journal::{JournalFacts, ParentKind, Quorum, read_journal_facts};

use crate::error::CliError;
use journal_daemon::Home;
use journal_daemon::hex::{digest_hex, typed_id};
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::sign::random_32;
use journal_daemon::write::{choose_parents, write_entry};

/// Freeze the journal at its latest entries. `successor` is the ID of the
/// journal it continues in, if any, as `successor` printed it.
pub fn archive(
    home: &Home,
    open: &mut OpenJournal,
    successor: Option<&str>,
) -> Result<Id, CliError> {
    let state = open.store.state();
    let admins = state.current().admins.len();
    if admins > 1 {
        return Err(CliError::NeedsQuorum(admins / 2 + 1));
    }
    let (successor, snapshot) = match successor {
        Some(text) => {
            let (next, end) = successor_here(home, open.store.id(), text)?;
            (Some(next), Some(end))
        }
        None => (None, None),
    };
    let final_heads = choose_parents(state, open.store.placed(), None);
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&random_32()?[..16]);
    let facts = JournalFacts::Archive {
        successor,
        snapshot,
        final_heads,
        quorum: Quorum {
            nonce,
            approvals: Vec::new(),
        },
    };
    Ok(write_entry(open, &facts, None)?)
}

/// The successor named by `text`, which must be here and continue `old`,
/// and the last part of its snapshot: the start the admins approve.
fn successor_here(home: &Home, old: Id, text: &str) -> Result<(Id, Id), CliError> {
    let next = typed_id(text).ok_or_else(|| CliError::NotFound(text.to_string()))?;
    let not_one = || CliError::NotASuccessor(text.to_string());
    let open = journals::open(home, &digest_hex(&next)).map_err(|_| not_one())?;
    let genesis = open
        .store
        .placed()
        .iter()
        .find(|e| e.id == next)
        .ok_or_else(not_one)?;
    let continues_old = matches!(
        read_journal_facts(&genesis.envelope),
        Ok(JournalFacts::Genesis { parent: Some(parent), .. })
            if parent.journal == old && parent.kind == ParentKind::Successor
    );
    let end = open.store.state().snapshot.as_ref().map(|s| s.end);
    match (continues_old, end) {
        (true, Some(end)) => Ok((next, end)),
        _ => Err(not_one()),
    }
}
