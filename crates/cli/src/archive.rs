//! Archiving a journal (SPEC §7.2). It takes an admin quorum; the CLI
//! offers it only when your own approval is enough, as in a journal with
//! one admin. The app gathers approvals from the others.

use journal_core::Id;

use crate::error::CliError;
use journal_daemon::Home;
use journal_daemon::archive::{archive_facts, successor_start};
use journal_daemon::hex::{digest_hex, typed_id};
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::write::write_entry;

/// Freeze the journal at its latest entries. `successor` is the ID of the
/// journal it continues in, if any, as `successor` printed it.
pub fn archive(
    home: &Home,
    open: &mut OpenJournal,
    successor: Option<&str>,
) -> Result<Id, CliError> {
    let admins = open.store.state().current().admins.len();
    if admins > 1 {
        return Err(CliError::NeedsQuorum(admins / 2 + 1));
    }
    let successor = match successor {
        Some(text) => {
            let next = typed_id(text).ok_or_else(|| CliError::NotFound(text.to_string()))?;
            let next_open = journals::open(home, &digest_hex(&next))?;
            Some((next, successor_start(&next_open.store, open.store.id())?))
        }
        None => None,
    };
    let facts = archive_facts(&open.store, successor)?;
    Ok(write_entry(open, &facts, None)?)
}
