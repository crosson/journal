//! Turning the words typed into a command.

use std::path::PathBuf;

use crate::error::CliError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Init,
    WhoAmI,
    NewIdentity,
    CreateJournal {
        name: String,
        blank: bool,
    },
    ListJournals,
    CreateTopic {
        journal: String,
        title: String,
        description: String,
        mods_only: bool,
    },
    ListTopics {
        journal: String,
    },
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
    let mut words: Vec<String> = rest.to_vec();
    let blank = take_flag(&mut words, "--blank");
    let mods_only = take_flag(&mut words, "--mods-only");
    let description = take_value(&mut words, "--description")?.unwrap_or_default();
    let names: Vec<&str> = words.iter().map(String::as_str).collect();
    let command = match names.as_slice() {
        [] | ["help"] | ["--help"] | ["-h"] => Command::Help,
        ["init"] => Command::Init,
        ["whoami"] => Command::WhoAmI,
        ["identity", "new"] => Command::NewIdentity,
        ["journal", "create", name] => Command::CreateJournal {
            name: name.to_string(),
            blank,
        },
        ["journals"] => Command::ListJournals,
        ["topic", "create", journal, title] => Command::CreateTopic {
            journal: journal.to_string(),
            title: title.to_string(),
            description,
            mods_only,
        },
        ["topics", journal] => Command::ListTopics {
            journal: journal.to_string(),
        },
        _ => {
            let typed = names.join(" ");
            return Err(CliError::Usage(format!("I don't understand '{typed}'")));
        }
    };
    Ok(Typed { home, command })
}

/// Remove `flag` from the words. True if it was there.
fn take_flag(words: &mut Vec<String>, flag: &str) -> bool {
    let before = words.len();
    words.retain(|w| w != flag);
    words.len() != before
}

/// Remove `flag VALUE` from the words and return the value.
fn take_value(words: &mut Vec<String>, flag: &str) -> Result<Option<String>, CliError> {
    let Some(at) = words.iter().position(|w| w == flag) else {
        return Ok(None);
    };
    if at + 1 >= words.len() {
        return Err(CliError::Usage(format!("{flag} needs a value")));
    }
    let value = words.remove(at + 1);
    words.remove(at);
    Ok(Some(value))
}

pub const HELP: &str = "\
journal: a forum with no server (testing tool)

usage: journal [--home DIR] COMMAND

commands:
  init            make your seed and data folder (default ~/.journal)
  whoami          show where your data lives and your identities
  identity new    make a fresh identity (founding or joining makes one too)

  journal create NAME [--blank]
                  found a journal with a fresh identity; the Classic forum
                  template (Admin + General topics, pinned Rules) unless --blank
  journals        list your journals
  topic create JOURNAL TITLE [--mods-only] [--description TEXT]
  topics JOURNAL  list a journal's topics

  JOURNAL is a journal's name or the start of its ID (4+ hex digits).
  help            show this

This is a testing tool. It keeps your seed unencrypted in DIR/seed.
";
