//! Reading a journal: topic lists, one thread, and search (SPEC §5, §9.5).

use std::io::Write;

use journal_core::Id;
use journal_core::display::proquint_name;
use journal_core::journal::Status;
use journal_daemon::DaemonError;
use journal_daemon::mutes::Muted;
use journal_daemon::read::{self, CommentItem, Note, PostItem, Sort};
use journal_daemon::sign::now_ms;

use crate::error::CliError;
use journal_daemon::hex::{digest_hex, short};
use journal_daemon::journals::OpenJournal;

/// Posts, pinned first, then latest activity. Deleted posts drop out of
/// lists (SPEC §9.6). `topic` limits it to one topic.
pub fn list(open: &OpenJournal, topic: Option<Id>, out: &mut impl Write) -> Result<(), CliError> {
    if let Some(archive) = read::archived(&open.store) {
        write!(out, "Archived {}; read-only.", utc_time(archive.ts))?;
        if let Some(next) = archive.successor {
            write!(out, " It continues in {}.", digest_hex(&next))?;
        }
        writeln!(out)?;
    }
    let posts = all_posts(open, topic.as_ref())?;
    if posts.is_empty() {
        writeln!(out, "No posts yet.")?;
    }
    for post in posts {
        let mut notes = Vec::new();
        if post.pinned {
            notes.push("pinned");
        }
        if post.locked {
            notes.push("locked");
        }
        let title = match &post.note {
            None => clean(&post.title),
            Some(note) => format!("[{}]", note.status.name()),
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

/// Every page of posts, pinned first.
fn all_posts(open: &OpenJournal, topic: Option<&Id>) -> Result<Vec<PostItem>, CliError> {
    let now = now_ms();
    let all = Muted::default();
    let first = read::posts(&open.store, topic, Sort::LatestActivity, 0, &all, now)?;
    let (mut more, mut next) = (first.more, first.next);
    let mut sorted = first.posts;
    while more {
        let page = read::posts(&open.store, topic, Sort::LatestActivity, next, &all, now)?;
        (more, next) = (page.more, page.next);
        sorted.extend(page.posts);
    }
    let mut found = first.pinned;
    found.extend(sorted);
    Ok(found)
}

/// One post and its comments, oldest first. `reveal` shows hidden and held
/// words, like the reveal toggle in the app.
pub fn show(
    open: &OpenJournal,
    post: Id,
    reveal: bool,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let shown = match read::post(&open.store, &post) {
        Err(DaemonError::NoSuchPost) => return Err(CliError::NotFound(short(&post))),
        other => other?,
    };
    let item = &shown.item;
    writeln!(out, "{}  by {}", short(&item.id), person(&item.author))?;
    if let Some(note) = &item.note {
        writeln!(out, "{}", note_text(note))?;
    }
    let words = match (&shown.words, reveal) {
        (Some(words), _) => Some((item.title.clone(), words.clone())),
        (None, true) => {
            read::reveal(&open.store, &post).map(|r| (r.title.unwrap_or_default(), r.words))
        }
        (None, false) => None,
    };
    if let Some((title, words)) = words {
        writeln!(out, "# {}", clean(&title))?;
        writeln!(out, "{}", clean(&words))?;
    }
    writeln!(out, "({} stars)", item.stars)?;
    for comment in all_comments(open, &post)? {
        writeln!(out)?;
        writeln!(
            out,
            "  {}  by {}",
            short(&comment.id),
            person(&comment.author)
        )?;
        if let Some(note) = &comment.note {
            writeln!(out, "  {}", note_text(note))?;
        }
        let words = match (&comment.words, reveal) {
            (Some(words), _) => Some(words.clone()),
            (None, true) => read::reveal(&open.store, &comment.id).map(|r| r.words),
            (None, false) => None,
        };
        for line in clean(&words.unwrap_or_default()).lines() {
            writeln!(out, "  {line}")?;
        }
    }
    Ok(())
}

fn all_comments(open: &OpenJournal, post: &Id) -> Result<Vec<CommentItem>, CliError> {
    let now = now_ms();
    let mut found = Vec::new();
    loop {
        let page = read::comments(&open.store, post, found.len(), now)?;
        found.extend(page.comments);
        if !page.more {
            return Ok(found);
        }
    }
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

/// What to show in place of words that aren't shown (SPEC §9.5).
fn note_text(note: &Note) -> String {
    let by_mod = || {
        note.by.map(|who| {
            let reason = note.reason.as_deref().unwrap_or("no reason given");
            format!("{}: {reason}", person(&who))
        })
    };
    match note.status {
        Status::Shown => String::new(),
        Status::Held => "[waiting for a mod to approve]".to_string(),
        Status::Deleted => "[deleted by author]".to_string(),
        Status::Hidden => match by_mod() {
            Some(who) => format!("[hidden by {who}]"),
            None => "[hidden]".to_string(),
        },
        Status::Pruned => match by_mod() {
            Some(who) => format!("[removed by {who}]"),
            None => "[removed by an admin]".to_string(),
        },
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

/// A claimed time as "2026-11-19 14:05 UTC". A time in the future is shown
/// as now, so it gets no boost (SPEC §11).
pub fn utc_time(ms: u64) -> String {
    let secs = ms.min(now_ms()) / 1000;
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let (year, month, day) = date_from_days(days);
    let minutes = (secs % 86_400) / 60;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        minutes / 60,
        minutes % 60
    )
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's method).
fn date_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}
