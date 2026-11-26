//! Setting up: your home, identities, journals, and topics.

use std::io::Write;

use journal_core::journal::PostRights;
use journal_core::seed::SEED_LEN;
use journal_core::{Id, Seed, Zeroizing};

use crate::args::Command;
use crate::error::CliError;
use crate::{fork, successor, topics};
use journal_daemon::Home;
use journal_daemon::hex::{digest_hex, short};
use journal_daemon::{journals, me, put_away};

pub fn run_setup(home: &Home, command: Command, out: &mut impl Write) -> Result<(), CliError> {
    match command {
        Command::Init => init(home, out)?,
        Command::WhoAmI => whoami(home, out)?,
        Command::NewIdentity => new_identity(home, out)?,
        Command::CreateJournal {
            name,
            blank,
            private,
        } => create_journal(home, &name, blank, private, out)?,
        Command::ListJournals => list_journals(home, out)?,
        Command::Demo { name } => make_demo(home, &name, out)?,
        Command::SetName { journal, name, bio } => {
            let seed = crate::seed_file::read_seed(home)?;
            let open = journals::open(home, &journal)?;
            me::set_profile(home, &seed, &open.me, Some(&name), bio.as_deref())?;
            writeln!(out, "Others now see you as '{}' here.", name.trim())?;
        }
        Command::Fork {
            journal,
            name,
            private,
        } => fork_journal(home, &journal, &name, private, out)?,
        Command::Successor {
            journal,
            name,
            months,
        } => start_successor(home, &journal, &name, months, out)?,
        Command::CreateTopic {
            journal,
            title,
            description,
            mods_only,
        } => {
            let rights = if mods_only {
                PostRights::Mods
            } else {
                PostRights::Members
            };
            let mut open = journals::open(home, &journal)?;
            let id = topics::create_topic(&mut open, &title, &description, rights)?;
            writeln!(out, "Made topic {}", short(&id))?;
        }
        Command::ListTopics { journal } => {
            let open = journals::open(home, &journal)?;
            for topic in topics::list_topics(&open)? {
                let mut notes = Vec::new();
                if topic.post_rights == "mods" {
                    notes.push("mods post");
                }
                if topic.archived {
                    notes.push("archived");
                }
                let notes = if notes.is_empty() {
                    String::new()
                } else {
                    format!("  ({})", notes.join(", "))
                };
                writeln!(out, "{}  {}{}", short(&topic.id), topic.title, notes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn init(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    let seed = new_seed()?;
    crate::seed_file::set_up(home, &seed)?;
    writeln!(out, "Set up {}", home.dir().display())?;
    writeln!(out)?;
    writeln!(
        out,
        "Your 24 words (write them down; they back up every key):"
    )?;
    writeln!(out, "  {}", *Zeroizing::new(seed.to_words()))?;
    writeln!(out)?;
    writeln!(
        out,
        "Testing tool: the words are also saved, unencrypted, in {}",
        crate::seed_file::seed_file(home).display()
    )?;
    Ok(())
}

fn whoami(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    crate::seed_file::read_seed(home)?;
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
            digest_hex(&identity.id)
        )?;
    }
    Ok(())
}

fn new_identity(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    let seed = crate::seed_file::read_seed(home)?;
    let identity = me::new_identity(home, &seed)?;
    writeln!(
        out,
        "Made identity {}: {}",
        identity.branch,
        digest_hex(&identity.id)
    )?;
    Ok(())
}

fn make_demo(home: &Home, name: &str, out: &mut impl Write) -> Result<(), CliError> {
    let seed = crate::seed_file::read_seed(home)?;
    let made = crate::demo::make(home, &seed, name)?;
    writeln!(
        out,
        "Made '{name}': {} posts, {} comments, {} stars by {} made-up people and you.",
        made.posts, made.comments, made.stars, made.people
    )?;
    writeln!(out, "ID: {}", digest_hex(&made.journal))?;
    writeln!(
        out,
        "Try it: JOURNAL_HOME={} cargo run -p journal-app",
        home.dir().display()
    )?;
    Ok(())
}

fn create_journal(
    home: &Home,
    name: &str,
    blank: bool,
    private: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let seed = crate::seed_file::read_seed(home)?;
    let mut open = journals::create(home, &seed, name, private)?;
    if !blank {
        topics::classic_template(&mut open)?;
    }
    writeln!(out, "Founded '{name}': {}", digest_hex(&open.store.id()))?;
    writeln!(out, "You are identity {} in it.", open.me.branch)?;
    Ok(())
}

fn start_successor(
    home: &Home,
    journal: &str,
    name: &str,
    months: u16,
    out: &mut impl Write,
) -> Result<(), CliError> {
    crate::seed_file::read_seed(home)?;
    let open = successor::successor(home, journal, name, months)?;
    let id = digest_hex(&open.store.id());
    let carried = open.store.state().inherited.len();
    writeln!(out, "Started '{name}': {id}")?;
    writeln!(
        out,
        "It carries {carried} old entries. The members and admins came along."
    )?;
    writeln!(
        out,
        "Next, freeze the old one: journal {journal} archive --successor {id}"
    )?;
    Ok(())
}

fn fork_journal(
    home: &Home,
    journal: &str,
    name: &str,
    private: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    crate::seed_file::read_seed(home)?;
    let open = fork::fork(home, journal, name, private)?;
    writeln!(
        out,
        "Forked into '{name}': {}",
        digest_hex(&open.store.id())
    )?;
    writeln!(
        out,
        "You are its admin, as identity {}. Members and history came along.",
        open.me.branch
    )?;
    writeln!(
        out,
        "To tell members about it: journal {name} link (forks are never announced for you)."
    )?;
    Ok(())
}

fn list_journals(home: &Home, out: &mut impl Write) -> Result<(), CliError> {
    crate::seed_file::read_seed(home)?;
    let all = journals::list(home)?;
    if all.is_empty() {
        writeln!(out, "No journals yet.")?;
    }
    let away = put_away::ids(home)?;
    for journal in all {
        let mut about = role_in(home, &journal.id);
        if away.contains(&journal.id) {
            about.push_str(", put away");
        }
        writeln!(out, "{}  {}  ({about})", short(&journal.id), journal.name)?;
    }
    Ok(())
}

/// Your place in a journal: "admin", "mod", "member", "member, on
/// probation", or "not in it yet". Says so if it won't open, say because
/// `serve` has it.
fn role_in(home: &Home, journal: &Id) -> String {
    let Ok(open) = journals::open(home, &digest_hex(journal)) else {
        return "can't open it now".to_string();
    };
    let viewer = open.store.viewer();
    let found = viewer
        .members()
        .into_iter()
        .find(|m| m.identity == open.me.id);
    match found {
        None => "not in it yet".to_string(),
        Some(m) if m.probation => "member, on probation".to_string(),
        Some(m) => m.role.map_or("member", |r| r.name()).to_string(),
    }
}

fn new_seed() -> Result<Seed, CliError> {
    let mut bytes = Zeroizing::new([0u8; SEED_LEN]);
    getrandom::fill(&mut *bytes).map_err(|_| journal_daemon::DaemonError::NoRandomness)?;
    Ok(Seed::from_bytes(*bytes))
}
