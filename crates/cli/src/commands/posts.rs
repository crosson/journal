//! Writing and reading posts and comments.

use std::io::{Read, Write};

use crate::args::Command;
use crate::error::CliError;
use crate::{content, read};
use journal_daemon::Home;
use journal_daemon::hex::short;
use journal_daemon::journals;

/// Commands that read or write posts and comments.
pub fn run_content(
    home: &Home,
    command: Command,
    input: &mut impl Read,
    out: &mut impl Write,
) -> Result<(), CliError> {
    match command {
        Command::Post {
            journal,
            topic,
            title,
            text,
        } => {
            let text = content::text_or_input(text, input)?;
            let mut open = journals::open(home, &journal)?;
            let id = content::post(&mut open, &topic, &title, &text)?;
            writeln!(out, "Posted {}", short(&id))?;
        }
        Command::Comment {
            journal,
            post,
            text,
        } => {
            let text = content::text_or_input(text, input)?;
            let mut open = journals::open(home, &journal)?;
            let id = content::comment(&mut open, &post, &text)?;
            writeln!(out, "Commented {}", short(&id))?;
        }
        Command::Edit {
            journal,
            target,
            title,
            text,
        } => {
            let text = content::text_or_input(text, input)?;
            let mut open = journals::open(home, &journal)?;
            let id = content::edit(&mut open, &target, title.as_deref(), &text)?;
            writeln!(out, "Edited ({})", short(&id))?;
        }
        Command::Delete { journal, target } => {
            let mut open = journals::open(home, &journal)?;
            content::delete(&mut open, &target)?;
            writeln!(out, "Deleted.")?;
        }
        Command::Star { journal, post, on } => {
            let mut open = journals::open(home, &journal)?;
            content::star(&mut open, &post, on)?;
            writeln!(out, "{}", if on { "Starred." } else { "Unstarred." })?;
        }
        Command::List { journal, topic } => {
            let open = journals::open(home, &journal)?;
            let topic = match topic {
                Some(which) => Some(content::find_topic(&open, &which)?),
                None => None,
            };
            read::list(&open, topic, out)?;
        }
        Command::Show {
            journal,
            post,
            reveal,
        } => {
            let open = journals::open(home, &journal)?;
            let post = content::find_entry(&open, &post)?;
            read::show(&open, post, reveal, out)?;
        }
        Command::Search { journal, text } => {
            let open = journals::open(home, &journal)?;
            read::search(&open, &text, out)?;
        }
        _ => {}
    }
    Ok(())
}
