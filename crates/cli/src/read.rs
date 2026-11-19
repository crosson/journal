//! Reading a journal: topic lists, one thread, and search (SPEC §5, §9.5).

use std::io::Write;

use journal_core::Id;
use journal_core::display::proquint_name;
use journal_core::journal::{CommentView, JournalView, PostView, Status};

use crate::error::CliError;
use crate::hex::short;
use crate::journals::OpenJournal;

/// Posts, pinned first, then latest activity. Deleted posts drop out of
/// lists (SPEC §9.6). `topic` limits it to one topic.
pub fn list(open: &OpenJournal, topic: Option<Id>, out: &mut impl Write) -> Result<(), CliError> {
    let view = open.store.view();
    let mut posts: Vec<&PostView> = view
        .posts
        .iter()
        .filter(|p| p.status != Status::Deleted)
        .filter(|p| topic.is_none_or(|t| p.topic == t))
        .collect();
    posts.sort_by(|a, b| {
        let pin = |p: &PostView| p.pin.map_or(u32::MAX, u32::from);
        pin(a)
            .cmp(&pin(b))
            .then(b.last_activity.cmp(&a.last_activity))
            .then(a.id.cmp(&b.id))
    });
    if posts.is_empty() {
        writeln!(out, "No posts yet.")?;
    }
    for post in posts {
        let mut notes = Vec::new();
        if post.pin.is_some() {
            notes.push("pinned");
        }
        if post.locked {
            notes.push("locked");
        }
        let title = match post.status {
            Status::Shown => clean(&post.title),
            other => format!("[{}]", other.name()),
        };
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!("[{}] ", notes.join(", "))
        };
        writeln!(
            out,
            "{}  {notes}{title}  by {}  ({} comments, {} stars)",
            short(&post.id),
            person(&post.author),
            post.comments,
            post.stars
        )?;
    }
    Ok(())
}

/// One post and its comments, oldest first. `reveal` shows hidden and held
/// words, like the reveal toggle in the app.
pub fn show(
    open: &OpenJournal,
    post: Id,
    reveal: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let view = open.store.view();
    let Some(shown) = view.posts.iter().find(|p| p.id == post) else {
        return Err(CliError::NotFound(short(&post)));
    };
    writeln!(out, "{}  by {}", short(&shown.id), person(&shown.author))?;
    let note = status_note(&view, &shown.id, shown.status);
    if shown.status == Status::Shown || (reveal && note_can_reveal(shown.status)) {
        if let Some(note) = &note {
            writeln!(out, "{note}")?;
        }
        writeln!(out, "# {}", clean(&shown.title))?;
        writeln!(out, "{}", clean(&shown.words))?;
    } else if let Some(note) = note {
        writeln!(out, "{note}")?;
    }
    writeln!(out, "({} stars)", shown.stars)?;
    let mut comments: Vec<&CommentView> = view.comments.iter().filter(|c| c.post == post).collect();
    comments.sort_by(|a, b| a.time.cmp(&b.time).then(a.id.cmp(&b.id)));
    for comment in comments {
        writeln!(out)?;
        writeln!(
            out,
            "  {}  by {}",
            short(&comment.id),
            person(&comment.author)
        )?;
        let note = status_note(&view, &comment.id, comment.status);
        if let Some(note) = &note {
            writeln!(out, "  {note}")?;
        }
        if comment.status == Status::Shown || (reveal && note_can_reveal(comment.status)) {
            for line in clean(&comment.words).lines() {
                writeln!(out, "  {line}")?;
            }
        }
    }
    Ok(())
}

pub fn search(open: &OpenJournal, text: &str, out: &mut impl Write) -> Result<(), CliError> {
    let found = open.store.index().search(text)?;
    if found.is_empty() {
        writeln!(out, "Nothing found.")?;
    }
    let view = open.store.view();
    for id in found {
        if let Some(post) = view.posts.iter().find(|p| p.id == id) {
            writeln!(out, "{}  post: {}", short(&id), clean(&post.title))?;
        } else if let Some(comment) = view.comments.iter().find(|c| c.id == id) {
            let one_line = clean(&comment.words).replace(['\n', '\t'], " ");
            let start: String = one_line.chars().take(60).collect();
            writeln!(
                out,
                "{}  comment on {}: {start}",
                short(&id),
                short(&comment.post)
            )?;
        }
    }
    Ok(())
}

/// Hidden and held words are one click away; removed ones are gone.
fn note_can_reveal(status: Status) -> bool {
    matches!(status, Status::Hidden | Status::Held)
}

/// What to show in place of words that aren't shown (SPEC §9.5).
fn status_note(view: &JournalView, id: &Id, status: Status) -> Option<String> {
    let by_mod = |action: &str| {
        view.mod_log
            .iter()
            .filter(|a| a.target == Some(*id) && a.action == action)
            .max_by_key(|a| a.time)
            .map(|a| {
                let reason = a.reason.map_or("no reason given", |r| r.name());
                format!("{}: {reason}", person(&a.who))
            })
    };
    match status {
        Status::Shown => None,
        Status::Held => Some("[waiting for a mod to approve]".to_string()),
        Status::Deleted => Some("[deleted by author]".to_string()),
        Status::Hidden => Some(match by_mod("mod.hide") {
            Some(who) => format!("[hidden by {who}]"),
            None => "[hidden]".to_string(),
        }),
        Status::Pruned => Some(match by_mod("mod.prune") {
            Some(who) => format!("[removed by {who}]"),
            None => "[removed by an admin]".to_string(),
        }),
    }
}

/// "~lusab-dorif", a name for recognition only (SPEC §4.7).
fn person(id: &Id) -> String {
    format!("~{}", proquint_name(id))
}

/// Words from the network are data. Drop control characters before they
/// reach the terminal, so a post can't send it commands.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}
