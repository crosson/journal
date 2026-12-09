//! Turning the words typed into a command.

use std::path::PathBuf;

use crate::error::CliError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Init,
    WhoAmI,
    NewIdentity,
    CreateJournal {
        name: String,
        blank: bool,
        private: bool,
    },
    ListJournals,
    /// Renew this computer's device certs now, for a year (SPEC §4.4).
    Renew,
    Demo {
        name: String,
    },
    Fork {
        journal: String,
        name: String,
        private: bool,
    },
    Successor {
        journal: String,
        name: String,
        months: u16,
    },
    CreateTopic {
        journal: String,
        title: String,
        description: String,
        mods_only: bool,
    },
    ListTopics {
        journal: String,
    },
    SetName {
        journal: String,
        name: String,
        bio: Option<String>,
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
    /// A link with no invite, for people already in the journal.
    ShareLink {
        journal: String,
    },
    Export {
        journal: String,
        dir: PathBuf,
    },
    Join {
        link: String,
        dir: PathBuf,
    },
    /// Join over the network, from the link's peers or `via`.
    JoinOnline {
        link: String,
        via: Option<String>,
        lan: bool,
    },
    Import {
        dir: PathBuf,
    },
    /// Serve every journal here until stopped.
    Serve {
        lan: bool,
        port: u16,
    },
    /// Sync one journal with these peers, once.
    Sync {
        journal: String,
        peers: Vec<String>,
        lan: bool,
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
    Archive {
        journal: String,
        successor: Option<String>,
    },
    Members {
        journal: String,
    },
    ModLog {
        journal: String,
    },
    /// Off the list and no sync, but kept (SPEC §12.2).
    PutAway {
        journal: String,
    },
    BringBack {
        journal: String,
    },
    /// Sign a leave, sync it, then delete from this computer (SPEC §6).
    Leave {
        journal: String,
        delete_words: bool,
        sure: bool,
        lan: bool,
    },
    /// Delete from this computer; `sure` must be given.
    DeleteLocal {
        journal: String,
        sure: bool,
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
    let lan = take_flag(&mut words, "--lan");
    let private = take_flag(&mut words, "--private");
    let sure = take_flag(&mut words, "--sure");
    let delete_words = take_flag(&mut words, "--delete-my-words");
    let via = take_value(&mut words, "--via")?;
    let port = match take_value(&mut words, "--port")? {
        None => 0,
        Some(n) => n
            .parse::<u16>()
            .map_err(|_| CliError::Usage("--port must be a number".to_string()))?,
    };
    let description = take_value(&mut words, "--description")?.unwrap_or_default();
    let text = take_value(&mut words, "--text")?;
    let title = take_value(&mut words, "--title")?;
    let reason = take_value(&mut words, "--reason")?;
    let note = take_value(&mut words, "--note")?;
    let bio = take_value(&mut words, "--bio")?;
    let successor = take_value(&mut words, "--successor")?;
    let position = match take_value(&mut words, "--position")? {
        None => 1,
        Some(n) => n
            .parse::<u16>()
            .map_err(|_| CliError::Usage("--position must be a number".to_string()))?,
    };
    let months = match take_value(&mut words, "--carry-months")? {
        None => 12,
        Some(n) => n
            .parse::<u16>()
            .map_err(|_| CliError::Usage("--carry-months must be a number".to_string()))?,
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
        ["--version"] | ["version"] => Command::Version,
        ["init"] => Command::Init,
        ["whoami"] => Command::WhoAmI,
        ["identity", "new"] => Command::NewIdentity,
        ["create", name] => Command::CreateJournal {
            name: name.to_string(),
            blank,
            private,
        },
        ["journals"] => Command::ListJournals,
        ["renew"] => Command::Renew,
        ["demo"] => Command::Demo {
            name: "Demo".to_string(),
        },
        ["demo", name] => Command::Demo {
            name: name.to_string(),
        },
        [journal, "topic", "create", title] => Command::CreateTopic {
            journal: journal.to_string(),
            title: title.to_string(),
            description,
            mods_only,
        },
        [journal, "fork", name] => Command::Fork {
            journal: journal.to_string(),
            name: name.to_string(),
            private,
        },
        [journal, "successor", name] => Command::Successor {
            journal: journal.to_string(),
            name: name.to_string(),
            months,
        },
        [journal, "topics"] => Command::ListTopics {
            journal: journal.to_string(),
        },
        [journal, "name", name] => Command::SetName {
            journal: journal.to_string(),
            name: name.to_string(),
            bio,
        },
        [journal, "post", topic, post_title] => Command::Post {
            journal: journal.to_string(),
            topic: topic.to_string(),
            title: post_title.to_string(),
            text,
        },
        [journal, "comment", post] => Command::Comment {
            journal: journal.to_string(),
            post: post.to_string(),
            text,
        },
        [journal, "edit", target] => Command::Edit {
            journal: journal.to_string(),
            target: target.to_string(),
            title,
            text,
        },
        [journal, "delete", target] => Command::Delete {
            journal: journal.to_string(),
            target: target.to_string(),
        },
        [journal, "star", post] | [journal, "unstar", post] => Command::Star {
            journal: journal.to_string(),
            post: post.to_string(),
            on: names[1] == "star",
        },
        [journal, "list"] => Command::List {
            journal: journal.to_string(),
            topic: None,
        },
        [journal, "list", topic] => Command::List {
            journal: journal.to_string(),
            topic: Some(topic.to_string()),
        },
        [journal, "show", post] => Command::Show {
            journal: journal.to_string(),
            post: post.to_string(),
            reveal,
        },
        [journal, "search", text] => Command::Search {
            journal: journal.to_string(),
            text: text.to_string(),
        },
        [journal, "invite"] => Command::Invite {
            journal: journal.to_string(),
            uses,
        },
        [journal, "link"] => Command::ShareLink {
            journal: journal.to_string(),
        },
        [journal, "export", dir] => Command::Export {
            journal: journal.to_string(),
            dir: PathBuf::from(dir),
        },
        ["join", link] => Command::JoinOnline {
            link: link.to_string(),
            via,
            lan,
        },
        ["join", link, dir] => Command::Join {
            link: link.to_string(),
            dir: PathBuf::from(dir),
        },
        ["import", dir] => Command::Import {
            dir: PathBuf::from(dir),
        },
        ["serve"] => Command::Serve { lan, port },
        [journal, "sync", peers @ ..] => Command::Sync {
            journal: journal.to_string(),
            peers: peers.iter().map(|p| p.to_string()).collect(),
            lan,
        },
        [journal, "approve", target] => Command::Approve {
            journal: journal.to_string(),
            target: target.to_string(),
        },
        [journal, "hide" | "unhide", target] => Command::Hide {
            journal: journal.to_string(),
            target: target.to_string(),
            hidden: names[1] == "hide",
            reason,
            note,
        },
        [journal, "prune", target] => Command::Prune {
            journal: journal.to_string(),
            target: target.to_string(),
            reason,
            note,
        },
        [journal, "pin" | "unpin", post] => Command::Pin {
            journal: journal.to_string(),
            post: post.to_string(),
            position: (names[1] == "pin").then_some(position),
            reason,
        },
        [journal, "lock" | "unlock", post] => Command::Lock {
            journal: journal.to_string(),
            post: post.to_string(),
            locked: names[1] == "lock",
            reason,
        },
        [journal, "grant-mod", who] => Command::GrantMod {
            journal: journal.to_string(),
            who: who.to_string(),
        },
        [journal, "archive"] => Command::Archive {
            journal: journal.to_string(),
            successor,
        },
        [journal, "members"] => Command::Members {
            journal: journal.to_string(),
        },
        [journal, "modlog"] => Command::ModLog {
            journal: journal.to_string(),
        },
        [journal, "put-away"] => Command::PutAway {
            journal: journal.to_string(),
        },
        [journal, "bring-back"] => Command::BringBack {
            journal: journal.to_string(),
        },
        [journal, "leave"] => Command::Leave {
            journal: journal.to_string(),
            delete_words,
            sure,
            lan,
        },
        [journal, "delete-local"] => Command::DeleteLocal {
            journal: journal.to_string(),
            sure,
        },
        _ => return Err(crate::usage::explain(&names)),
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

usage: journal [--home DIR] COMMAND          things not inside a journal
       journal [--home DIR] JOURNAL COMMAND  things inside one journal
       journal --version                     show which release this is

Put the journal first, so you can press up and change only the end.

not inside a journal:
  init                  make your seed and data folder (default ~/.journal)
  whoami                show where your data lives and your identities
  identity new          make a fresh identity (create and join make one too)
  renew                 renew this computer's device certs for a year (each
                        command also renews ones that end within 60 days)
  journals              list your journals, your role in each, and which
                        you put away
  create NAME [--blank] [--private]
                        found a journal with a fresh identity; the Classic
                        forum (Admin + General topics, pinned Rules) unless
                        --blank; --private shares it only with members
  demo [NAME]           make a fake journal full of posts to try the app with
                        (use a fresh --home; default name Demo)
  join LINK [--via ADDRESS] [--lan]
                        join over the network, from the link's peers;
                        ADDRESS (IP:PORT, or NODE_ID@IP:PORT) says where
  join LINK DIR         join with an invite link, reading DIR (an export)
  import DIR            take in an export of a journal you are in
  serve [--lan] [--port N]
                        share every journal here, live, until Ctrl-C; prints
                        this machine's node ID and addresses
  help                  show this

inside a journal (JOURNAL is its name, or the start of its ID):
  JOURNAL fork NAME [--private]     start a new journal with the same members and
                                    history, and you as its only admin
  JOURNAL name NAME [--bio TEXT]    the name others see next to your sigil in
                                    this journal (your identity there)
  JOURNAL topics
  JOURNAL topic create TITLE [--mods-only] [--description TEXT]
  JOURNAL list [TOPIC]              posts, pinned first, then latest activity
  JOURNAL show POST [--reveal]      a post and its comments; --reveal shows hidden words
  JOURNAL search TEXT
  JOURNAL post TOPIC TITLE [--text TEXT]
  JOURNAL comment POST [--text TEXT]
  JOURNAL edit ID [--title TITLE] [--text TEXT]
  JOURNAL delete ID
  JOURNAL star POST                 (JOURNAL unstar POST takes it back)
  JOURNAL invite [--uses N]         make an invite; prints a link to give someone
  JOURNAL link                      a link with no invite, for people already in
                                    it (say, members of the journal a fork came from)
  JOURNAL export DIR                write the journal to a folder (say, a USB stick)
  JOURNAL sync [PEER...] [--lan]    sync once with these peers (NODE_ID or
                                    NODE_ID@IP:PORT, as serve prints them), or
                                    with the ones it remembers
  JOURNAL put-away                  off your list and not synced, but kept here
                                    (JOURNAL bring-back undoes it)
  JOURNAL leave --sure [--delete-my-words] [--lan]
                                    leave for good: everyone hears it; it syncs
                                    the leave, then deletes it from this computer
  JOURNAL delete-local --sure       delete it from this computer, and your key
                                    for it unless another journal here uses it;
                                    not leaving, and it can't be undone here
      Without --text, the words are read from what you pipe in.

moderation (the journal decides who may; REASON is spam, off_topic, rules, other):
  JOURNAL approve ID                let a held post or comment show, or graduate a member
  JOURNAL hide ID --reason REASON [--note TEXT]     (JOURNAL unhide ID)
  JOURNAL prune ID --reason REASON [--note TEXT]    admins only; words gone for good
  JOURNAL pin POST --reason REASON [--position N]   (JOURNAL unpin POST)
  JOURNAL lock POST --reason REASON                 (JOURNAL unlock POST)
  JOURNAL grant-mod MEMBER          make a member a mod (one admin)
  JOURNAL successor NAME [--carry-months N]
                                    start the next volume (admins only): members,
                                    topics, pins, and posts active in the last N
                                    months (12 if not given) come along
  JOURNAL archive [--successor ID]  freeze the journal for good (only when you are
                                    its one admin); ID is the journal it continues
                                    in, as successor printed it
  JOURNAL members                   who is in the journal, and their roles
  JOURNAL modlog                    every mod action, with who and why

  TOPIC is a topic's title or the start of its ID. POST and ID are the start
  of an entry's ID, as shown by list and show (4+ hex digits). MEMBER is a
  ~name or the start of an identity ID.

  --lan uses no relays or lookup: peers need @IP:PORT, and only the local
  network is reached. Without it, number0's public relays help peers find
  each other across the internet. While serve runs, other commands can't
  open its journals; stop it first.

This is a testing tool. It keeps your seed unencrypted in DIR/seed.
";
