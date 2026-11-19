#![forbid(unsafe_code)]

//! The `journal` command-line tool, for testing (PLAN.md Step 5).

use std::io::Write;

use journal_core::Seed;
use journal_core::seed::SEED_LEN;

pub mod args;
pub mod error;
pub mod hex;
pub mod home;
pub mod me;
pub mod sign;

use args::{Command, HELP};
pub use error::CliError;
use hex::id_to_hex;
use home::Home;

/// Run one command. `words` are what was typed after the program name.
pub fn run(words: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let typed = args::parse(words)?;
    let home = Home::find(typed.home)?;
    match typed.command {
        Command::Help => write!(out, "{HELP}")?,
        Command::Init => init(&home, out)?,
        Command::WhoAmI => whoami(&home, out)?,
        Command::NewIdentity => new_identity(&home, out)?,
    }
    Ok(())
}

fn init(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    let seed = new_seed()?;
    home.set_up(&seed)?;
    writeln!(out, "Set up {}", home.dir().display())?;
    writeln!(out)?;
    writeln!(
        out,
        "Your 24 words (write them down; they back up every key):"
    )?;
    writeln!(out, "  {}", seed.to_words())?;
    writeln!(out)?;
    writeln!(
        out,
        "Testing tool: the words are also saved, unencrypted, in {}",
        home.seed_file().display()
    )?;
    Ok(())
}

fn whoami(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    home.read_seed()?;
    writeln!(out, "Home: {}", home.dir().display())?;
    let mine = me::list(home)?;
    if mine.is_empty() {
        writeln!(out, "No identities yet.")?;
    }
    for identity in mine {
        writeln!(
            out,
            "Identity {}: {}",
            identity.branch,
            id_to_hex(&identity.id)
        )?;
    }
    Ok(())
}

fn new_identity(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    let seed = home.read_seed()?;
    let identity = me::new_identity(home, &seed)?;
    writeln!(
        out,
        "Made identity {}: {}",
        identity.branch,
        id_to_hex(&identity.id)
    )?;
    Ok(())
}

fn new_seed() -> Result<Seed, CliError> {
    let mut bytes = [0u8; SEED_LEN];
    getrandom::fill(&mut bytes).map_err(|_| CliError::NoRandomness)?;
    Ok(Seed::from_bytes(bytes))
}
