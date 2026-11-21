#![forbid(unsafe_code)]

//! The `journal` command-line tool, for testing (PLAN.md Step 5).

use std::io::{Read, Write};

pub mod archive;
pub mod args;
mod commands;
pub mod content;
pub mod error;
pub mod export;
pub mod fork;
pub mod fork_join;
pub mod hex;
pub mod home;
pub mod journals;
pub mod known_peers;
pub mod me;
pub mod moderation;
pub mod net_join;
pub mod node_key;
pub mod peer;
pub mod read;
pub mod sharing;
pub mod sign;
pub mod successor;
pub mod topics;
pub mod usage;
pub mod write;

pub use error::CliError;
use home::Home;

/// Run one command. `words` are what was typed after the program name;
/// `input` is what was piped in, read only when a command needs words.
pub fn run(words: &[String], input: &mut impl Read, out: &mut impl Write) -> Result<(), CliError> {
    let typed = args::parse(words)?;
    let home = Home::find(typed.home)?;
    commands::dispatch(&home, typed.command, input, out)
}
