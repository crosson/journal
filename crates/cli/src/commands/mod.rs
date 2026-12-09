//! Running each command.

use std::io::{Read, Write};

use crate::args::{Command, HELP};
use crate::error::CliError;
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, devices, me};

use crate::seed_file::read_seed;
use journal_daemon::seed_store::{SeedState, seed_state};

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
    if !matches!(command, Command::Help | Command::Version | Command::Init) {
        renew_quietly(home);
    }
    match command {
        Command::Help => write!(out, "{HELP}")?,
        Command::Version => writeln!(out, "journal {}", env!("CARGO_PKG_VERSION"))?,
        Command::Renew => renew_all(home, out)?,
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

/// Keep this computer able to post: renew certs that end within 60 days,
/// as the app does (SPEC §4.4). Never stops the command you typed.
fn renew_quietly(home: &Home) {
    if seed_state(home) != SeedState::Plain {
        return;
    }
    let renewed = read_seed(home)
        .map_err(|e| e.to_string())
        .and_then(|seed| devices::renew_due(home, &seed, now_ms()).map_err(|e| e.to_string()));
    if let Err(error) = renewed {
        eprintln!("journal: could not renew device certs: {error}");
    }
}

/// Renew every identity's cert here now, for a year.
fn renew_all(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    let seed = read_seed(home)?;
    let mut count = 0;
    for mine in me::list(home)? {
        devices::renew(home, &seed, &mine, now_ms())?;
        count += 1;
    }
    writeln!(
        out,
        "Renewed {count} device cert(s). They are good for a year."
    )?;
    Ok(())
}
