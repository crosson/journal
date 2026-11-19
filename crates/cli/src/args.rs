//! Turning the words typed into a command.

use std::path::PathBuf;

use crate::error::CliError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Init,
    WhoAmI,
    NewIdentity,
}

/// What was typed: an optional `--home DIR`, then a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub home: Option<PathBuf>,
    pub command: Command,
}

/// Read the words after the program name.
pub fn parse(words: &[String]) -> Result<Typed, CliError> {
    let mut rest = words;
    let mut home = None;
    if let [flag, dir, after @ ..] = rest
        && flag == "--home"
    {
        home = Some(PathBuf::from(dir));
        rest = after;
    }
    let command = match rest {
        [] => Command::Help,
        [name] if name == "help" || name == "--help" || name == "-h" => Command::Help,
        [name] if name == "init" => Command::Init,
        [name] if name == "whoami" => Command::WhoAmI,
        [a, b] if a == "identity" && b == "new" => Command::NewIdentity,
        [name, ..] => return Err(CliError::Usage(format!("unknown command '{name}'"))),
    };
    Ok(Typed { home, command })
}

pub const HELP: &str = "\
journal: a forum with no server (testing tool)

usage: journal [--home DIR] COMMAND

commands:
  init            make your seed and data folder (default ~/.journal)
  whoami          show where your data lives and your identities
  identity new    make a fresh identity (founding or joining makes one too)
  help            show this

This is a testing tool. It keeps your seed unencrypted in DIR/seed.
";
