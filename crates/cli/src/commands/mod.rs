//! Running each command.

use std::io::{Read, Write};

use crate::args::{Command, HELP};
use crate::error::CliError;
use journal_daemon::Home;

mod keeping;
mod moderate;
mod network;
mod posts;
mod setup;
mod sharing;

pub fn dispatch(
    home: &Home,
    command: Command,
    input: &mut impl Read,
    out: &mut impl Write,
) -> Result<(), CliError> {
    match command {
        Command::Help => write!(out, "{HELP}")?,
        Command::Init
        | Command::WhoAmI
        | Command::NewIdentity
        | Command::CreateJournal { .. }
        | Command::ListJournals
        | Command::Demo { .. }
        | Command::Fork { .. }
        | Command::Successor { .. }
        | Command::CreateTopic { .. }
        | Command::ListTopics { .. }
        | Command::SetName { .. } => setup::run_setup(home, command, out)?,
        Command::Invite { .. }
        | Command::ShareLink { .. }
        | Command::Export { .. }
        | Command::Join { .. }
        | Command::Import { .. } => sharing::run_sharing(home, command, out)?,
        Command::Approve { .. }
        | Command::Hide { .. }
        | Command::Prune { .. }
        | Command::Pin { .. }
        | Command::Lock { .. }
        | Command::GrantMod { .. }
        | Command::Archive { .. }
        | Command::Members { .. }
        | Command::ModLog { .. } => moderate::run_moderation(home, command, out)?,
        Command::PutAway { .. } | Command::BringBack { .. } | Command::DeleteLocal { .. } => {
            keeping::run_keeping(home, command, out)?
        }
        Command::Serve { .. }
        | Command::Sync { .. }
        | Command::JoinOnline { .. }
        | Command::Leave { .. } => network::run_network(home, command, out)?,
        command => posts::run_content(home, command, input, out)?,
    }
    Ok(())
}
