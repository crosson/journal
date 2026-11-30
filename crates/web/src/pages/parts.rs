//! Pieces more than one page uses. Each gives safe HTML.

use journal_core::Id;
use journal_core::display::{SIGIL_TILE, Sigil, sigil};
use journal_core::journal::Status;
use journal_daemon::read::{MentionItem, Note, PostItem, name_of};

use crate::html::escape;
use crate::names::Names;
use crate::time::ago;

/// Someone: sigil, the name they claim if any, and always their "~name",
/// since anyone can claim any name (SPEC §3).
pub fn person(id: &Id, names: &Names) -> String {
    let claimed = match names.get(id) {
        Some(name) => format!("<bdi>{}</bdi> ", escape(name)),
        None => String::new(),
    };
    format!(
        "<span class=\"person\">{}{claimed}{}</span>",
        sigil_svg(&sigil(id)),
        escape(&name_of(id))
    )
}

fn sigil_svg(sigil: &Sigil) -> String {
    let mut cells = String::new();
    for (y, row) in sigil.cells.iter().enumerate() {
        for (x, filled) in row.iter().enumerate() {
            if *filled {
                cells.push_str(&format!("M{x} {y}h1v1h-1z"));
            }
        }
    }
    format!(
        "<svg class=\"sigil\" viewBox=\"0 0 5 5\" aria-hidden=\"true\">\
         <path fill=\"{SIGIL_TILE}\" d=\"M0 0h5v5h-5z\"/>\
         <path fill=\"{}\" d=\"{cells}\"/></svg> ",
        sigil.color_hex()
    )
}

/// Words made by `to_web_html`, with each mention filled in.
pub fn fill_mentions(html: &str, mentions: &[MentionItem], names: &Names) -> String {
    let mut out = html.to_string();
    for (at, mention) in mentions.iter().enumerate() {
        let marker = format!(
            "<span class=\"mention\" data-mention=\"{}\"></span>",
            at + 1
        );
        out = out.replace(&marker, &format!("@{}", person(&mention.id, names)));
    }
    out
}

/// What shows in place of words that aren't shown (SPEC §9.5).
pub fn note_html(note: &Note, names: &Names) -> String {
    let by = match &note.by {
        Some(id) => format!(" by {}", person(id, names)),
        None => String::new(),
    };
    let why = match &note.reason {
        Some(reason) => format!(" · {}", escape(&reason.replace('_', " "))),
        None => String::new(),
    };
    match note.status {
        Status::Hidden => format!("Hidden{by}{why}"),
        Status::Pruned => format!("Removed{by}{why}"),
        Status::Held => "Waiting for a mod".to_string(),
        Status::Deleted => "[deleted by author]".to_string(),
        Status::Shown => "Not shown".to_string(),
    }
}

/// "Pinned · ~name · 3h ago · 2 comments · ★ 4 · Locked".
pub fn post_meta(item: &PostItem, names: &Names, now: u64) -> String {
    let mut parts = Vec::new();
    if item.pinned {
        parts.push("Pinned".to_string());
    }
    parts.push(person(&item.author, names));
    parts.push(ago(item.time, now));
    if item.comments > 0 {
        parts.push(comment_count(item.comments));
    }
    if item.stars > 0 {
        parts.push(format!("★ {}", item.stars));
    }
    if item.locked {
        parts.push("Locked".to_string());
    }
    format!("<span class=\"quiet meta\">{}</span>", parts.join(" · "))
}

pub fn comment_count(count: usize) -> String {
    match count {
        1 => "1 comment".to_string(),
        n => format!("{n} comments"),
    }
}
