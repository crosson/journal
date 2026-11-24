//! Invites, joining, and taking in someone's export (SPEC §6.6, §12).

use journal_daemon::journals::OpenJournal;
use journal_daemon::links;

use crate::error::CliError;

pub use journal_daemon::offline::{Took, import, join};

pub use journal_daemon::links::Link;

/// A link to this journal with no invite, for people already in it.
pub fn share_link(open: &OpenJournal, node: &[u8; 32]) -> String {
    links::share_link(&open.store, node)
}

/// Make an invite for `uses` people and return its link.
pub fn invite(open: &mut OpenJournal, uses: u16, node: &[u8; 32]) -> Result<String, CliError> {
    Ok(links::invite(&mut open.writer(), uses, node)?)
}

/// Read a journal link.
pub fn read_link(link: &str) -> Result<Link, CliError> {
    links::read_link(link).map_err(|_| CliError::BadLink(link.to_string()))
}
