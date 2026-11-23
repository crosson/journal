#![forbid(unsafe_code)]

//! The `journal` command-line tool, for testing (PLAN.md Step 5).

use std::io::{Read, Write};

pub mod archive;
pub mod args;
mod commands;
pub mod content;
pub mod demo;
mod demo_text;
pub mod error;
pub mod export;
pub mod fork;
pub mod fork_join;
pub mod known_peers;
pub mod moderation;
pub mod net_join;
pub mod node_key;
pub mod peer;
pub mod read;
pub mod seed_file;
pub mod sharing;
pub mod successor;
pub mod topics;
pub mod usage;

pub use error::CliError;

/// Run one command. `words` are what was typed after the program name;
/// `input` is what was piped in, read only when a command needs words.
pub fn run(words: &[String], input: &mut impl Read, out: &mut impl Write) -> Result<(), CliError> {
    let typed = args::parse(words)?;
    let home = seed_file::find_home(typed.home)?;
    commands::dispatch(&home, typed.command, input, out)
}
