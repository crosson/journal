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
    Post {
        journal: String,
        topic: String,
        title: String,
        text: Option<String>,
    },
    Comment {
        journal: String,
        post: String,
        text: Option<String>,
    },
    Edit {
        journal: String,
        target: String,
        title: Option<String>,
        text: Option<String>,
    },
    Delete {
        journal: String,
        target: String,
    },
    Star {
        journal: String,
        post: String,
        on: bool,
    },
    List {
        journal: String,
        topic: Option<String>,
    },
    Show {
        journal: String,
        post: String,
        reveal: bool,
    },
    Search {
        journal: String,
        text: String,
    },
    Invite {
        journal: String,
        uses: u16,
    },
    Export {
        journal: String,
        dir: PathBuf,
    },
    Join {
        link: String,
        dir: PathBuf,
    },
    Import {
        dir: PathBuf,
    },
    Approve {
        journal: String,
        target: String,
    },
    Hide {
        journal: String,
        target: String,
        hidden: bool,
        reason: Option<String>,
        note: Option<String>,
    },
    Prune {
        journal: String,
        target: String,
        reason: Option<String>,
        note: Option<String>,
    },
    Pin {
        journal: String,
        post: String,
        position: Option<u16>,
        reason: Option<String>,
    },
    Lock {
        journal: String,
        post: String,
        locked: bool,
        reason: Option<String>,
    },
    GrantMod {
        journal: String,
        who: String,
    },
    Members {
        journal: String,
    },
    ModLog {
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
    let reveal = take_flag(&mut words, "--reveal");
    let description = take_value(&mut words, "--description")?.unwrap_or_default();
    let text = take_value(&mut words, "--text")?;
    let title = take_value(&mut words, "--title")?;
    let reason = take_value(&mut words, "--reason")?;
    let note = take_value(&mut words, "--note")?;
    let position = match take_value(&mut words, "--position")? {
        None => 1,
        Some(n) => n
            .parse::<u16>()
            .map_err(|_| CliError::Usage("--position must be a number".to_string()))?,
    };
    let uses = match take_value(&mut words, "--uses")? {
        None => 1,
        Some(n) => n
            .parse::<u16>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| CliError::Usage("--uses must be 1 to 65535".to_string()))?,
    };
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
        ["post", journal, topic, post_title] => Command::Post {
            journal: journal.to_string(),
            topic: topic.to_string(),
            title: post_title.to_string(),
            text,
        },
        ["comment", journal, post] => Command::Comment {
            journal: journal.to_string(),
            post: post.to_string(),
            text,
        },
        ["edit", journal, target] => Command::Edit {
            journal: journal.to_string(),
            target: target.to_string(),
            title,
            text,
        },
        ["delete", journal, target] => Command::Delete {
            journal: journal.to_string(),
            target: target.to_string(),
        },
        ["star", journal, post] | ["unstar", journal, post] => Command::Star {
            journal: journal.to_string(),
            post: post.to_string(),
            on: names[0] == "star",
        },
        ["list", journal] => Command::List {
            journal: journal.to_string(),
            topic: None,
        },
        ["list", journal, topic] => Command::List {
            journal: journal.to_string(),
            topic: Some(topic.to_string()),
        },
        ["show", journal, post] => Command::Show {
            journal: journal.to_string(),
            post: post.to_string(),
            reveal,
        },
        ["search", journal, text] => Command::Search {
            journal: journal.to_string(),
            text: text.to_string(),
        },
        ["invite", journal] => Command::Invite {
            journal: journal.to_string(),
            uses,
        },
        ["export", journal, dir] => Command::Export {
            journal: journal.to_string(),
            dir: PathBuf::from(dir),
        },
        ["join", link, dir] => Command::Join {
            link: link.to_string(),
            dir: PathBuf::from(dir),
        },
        ["import", dir] => Command::Import {
            dir: PathBuf::from(dir),
        },
        ["approve", journal, target] => Command::Approve {
            journal: journal.to_string(),
            target: target.to_string(),
        },
        ["hide" | "unhide", journal, target] => Command::Hide {
            journal: journal.to_string(),
            target: target.to_string(),
            hidden: names[0] == "hide",
            reason,
            note,
        },
        ["prune", journal, target] => Command::Prune {
            journal: journal.to_string(),
            target: target.to_string(),
            reason,
            note,
        },
        ["pin" | "unpin", journal, post] => Command::Pin {
            journal: journal.to_string(),
            post: post.to_string(),
            position: (names[0] == "pin").then_some(position),
            reason,
        },
        ["lock" | "unlock", journal, post] => Command::Lock {
            journal: journal.to_string(),
            post: post.to_string(),
            locked: names[0] == "lock",
            reason,
        },
        ["grant-mod", journal, who] => Command::GrantMod {
            journal: journal.to_string(),
            who: who.to_string(),
        },
        ["members", journal] => Command::Members {
            journal: journal.to_string(),
        },
        ["modlog", journal] => Command::ModLog {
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

  post JOURNAL TOPIC TITLE [--text TEXT]
  comment JOURNAL POST [--text TEXT]
  edit JOURNAL ID [--title TITLE] [--text TEXT]
  delete JOURNAL ID
  star JOURNAL POST       (unstar JOURNAL POST to take it back)
                  Without --text, the words are read from what you pipe in.

  list JOURNAL [TOPIC]    posts, pinned first, then latest activity
  show JOURNAL POST [--reveal]
                  a post and its comments; --reveal shows hidden words
  search JOURNAL TEXT

  invite JOURNAL [--uses N]   make an invite; prints a link to give someone
  export JOURNAL DIR          write the journal to a folder (say, on a USB stick)
  join LINK DIR               join with an invite link, reading DIR (an export)
  import DIR                  take in an export of a journal you are in

moderation (the journal decides who may; REASON is spam, off_topic, rules, other):
  approve JOURNAL ID          let a held post or comment show, or graduate a member
  hide JOURNAL ID --reason REASON [--note TEXT]     (unhide JOURNAL ID)
  prune JOURNAL ID --reason REASON [--note TEXT]    admins only; words gone for good
  pin JOURNAL POST --reason REASON [--position N]   (unpin JOURNAL POST)
  lock JOURNAL POST --reason REASON                 (unlock JOURNAL POST)
  grant-mod JOURNAL MEMBER    make a member a mod (one admin)
  members JOURNAL             who is in the journal, and their roles
  modlog JOURNAL              every mod action, with who and why

  MEMBER is a ~name or the start of an identity ID.

  help            show this

  JOURNAL is a journal's name or the start of its ID (4+ hex digits).
  TOPIC is a topic's title or the start of its ID. POST and ID are the
  start of an entry's ID, as shown by list and show.

This is a testing tool. It keeps your seed unencrypted in DIR/seed.
";
