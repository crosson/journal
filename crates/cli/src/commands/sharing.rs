//! Invites, exports, joining, and importing.

use std::io::Write;

use crate::args::Command;
use crate::error::CliError;
use crate::node_key::node_key;
use crate::{export, sharing};
use journal_daemon::Home;
use journal_daemon::hex::digest_hex;
use journal_daemon::journals;

pub fn run_sharing(home: &Home, command: Command, out: &mut impl Write) -> Result<(), CliError> {
    match command {
        Command::Invite { journal, uses } => {
            let mut open = journals::open(home, &journal)?;
            let node = journal_daemon::node_id(&node_key(home)?);
            let link = sharing::invite(&mut open, uses, &node)?;
            writeln!(
                out,
                "Give this link to the person joining (it works {uses} time(s)):"
            )?;
            writeln!(out, "{link}")?;
        }
        Command::ShareLink { journal } => {
            let open = journals::open(home, &journal)?;
            let node = journal_daemon::node_id(&node_key(home)?);
            writeln!(out, "Members can join with this link (no invite needed):")?;
            writeln!(out, "{}", sharing::share_link(&open, &node))?;
        }
        Command::Export { journal, dir } => {
            let open = journals::open(home, &journal)?;
            let count = export::export(home, &open, &dir)?;
            writeln!(out, "Exported {count} entries to {}", dir.display())?;
        }
        Command::Join { link, dir } => {
            let seed = crate::seed_file::read_seed(home)?;
            let open = sharing::join(home, &seed, &link, &dir)?;
            writeln!(out, "Joined {}", digest_hex(&open.store.id()))?;
            writeln!(out, "You are identity {} in it.", open.me.branch)?;
            writeln!(
                out,
                "Export it back to the person who invited you, so they see you joined."
            )?;
        }
        Command::Import { dir } => {
            let (journal, took) = sharing::import(home, &dir)?;
            writeln!(
                out,
                "Took in {} new entries for {} ({} waiting, {} refused)",
                took.new,
                digest_hex(&journal),
                took.waiting,
                took.refused
            )?;
        }
        _ => {}
    }
    Ok(())
}
