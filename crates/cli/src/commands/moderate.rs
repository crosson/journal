//! Mod and admin commands.

use std::io::Write;

use crate::args::Command;
use crate::error::CliError;
use crate::{archive, moderation};
use journal_daemon::Home;
use journal_daemon::journals;

pub fn run_moderation(home: &Home, command: Command, out: &mut impl Write) -> Result<(), CliError> {
    match command {
        Command::Approve { journal, target } => {
            let mut open = journals::open(home, &journal)?;
            moderation::approve(&mut open, &target)?;
            writeln!(out, "Approved.")?;
        }
        Command::Hide {
            journal,
            target,
            hidden,
            reason,
            note,
        } => {
            let mut open = journals::open(home, &journal)?;
            if hidden {
                moderation::hide(&mut open, &target, reason.as_deref(), note.as_deref())?;
                writeln!(out, "Hidden.")?;
            } else {
                moderation::unhide(&mut open, &target)?;
                writeln!(out, "Unhidden.")?;
            }
        }
        Command::Prune {
            journal,
            target,
            reason,
            note,
        } => {
            let mut open = journals::open(home, &journal)?;
            moderation::prune(&mut open, &target, reason.as_deref(), note.as_deref())?;
            writeln!(
                out,
                "Pruned. The words are gone for good; the author keeps a copy."
            )?;
        }
        Command::Pin {
            journal,
            post,
            position,
            reason,
        } => {
            let mut open = journals::open(home, &journal)?;
            moderation::pin(&mut open, &post, position, reason.as_deref())?;
            writeln!(
                out,
                "{}",
                if position.is_some() {
                    "Pinned."
                } else {
                    "Unpinned."
                }
            )?;
        }
        Command::Lock {
            journal,
            post,
            locked,
            reason,
        } => {
            let mut open = journals::open(home, &journal)?;
            moderation::lock(&mut open, &post, locked, reason.as_deref())?;
            writeln!(out, "{}", if locked { "Locked." } else { "Unlocked." })?;
        }
        Command::GrantMod { journal, who } => {
            let mut open = journals::open(home, &journal)?;
            moderation::grant_mod(&mut open, &who)?;
            writeln!(out, "They are a mod now.")?;
        }
        Command::Archive { journal, successor } => {
            let mut open = journals::open(home, &journal)?;
            archive::archive(home, &mut open, successor.as_deref())?;
            writeln!(out, "Archived. The journal is read-only now.")?;
        }
        Command::Members { journal } => {
            let open = journals::open(home, &journal)?;
            moderation::members(&open, out)?;
        }
        Command::ModLog { journal } => {
            let open = journals::open(home, &journal)?;
            moderation::mod_log(&open, out)?;
        }
        _ => {}
    }
    Ok(())
}
