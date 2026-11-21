//! Archiving a journal (SPEC §7.2). It takes an admin quorum; the CLI
//! offers it only when your own approval is enough, as in a journal with
//! one admin. The app will gather approvals from the others.

use journal_core::Id;
use journal_core::journal::{JournalFacts, Quorum};

use crate::error::CliError;
use crate::hex::typed_id;
use crate::journals::OpenJournal;
use crate::sign::random_32;
use crate::write::{choose_parents, write_entry};

/// Freeze the journal at its latest entries. `successor` is the ID of the
/// journal it continues in, if any, as `create` or `fork` printed it.
pub fn archive(open: &mut OpenJournal, successor: Option<&str>) -> Result<Id, CliError> {
    let state = open.store.state();
    let admins = state.current().admins.len();
    if admins > 1 {
        return Err(CliError::NeedsQuorum(admins / 2 + 1));
    }
    let successor = match successor {
        Some(text) => Some(typed_id(text).ok_or_else(|| CliError::NotFound(text.to_string()))?),
        None => None,
    };
    let final_heads = choose_parents(state, open.store.placed(), None);
    let mut nonce = [0u8; 16];
    nonce.copy_from_slice(&random_32()?[..16]);
    let facts = JournalFacts::Archive {
        successor,
        snapshot: None,
        final_heads,
        quorum: Quorum {
            nonce,
            approvals: Vec::new(),
        },
    };
    write_entry(open, &facts, None)
}
