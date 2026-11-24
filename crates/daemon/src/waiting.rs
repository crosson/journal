//! What waits for a mod (SPEC §6.4): held posts and comments, and members
//! still on probation.

use journal_core::Id;
use journal_core::display::{Sigil, sigil};
use journal_core::journal::{Status, Viewer};
use journal_store::JournalStore;
use serde::Serialize;

use crate::json;
use crate::read::name_of;

/// Most held items listed at once, so a flood of spam stays quick.
pub const MAX_LISTED: usize = 200;

/// A little of the words, enough to judge by.
const SNIPPET_CHARS: usize = 300;

#[derive(Debug, Serialize)]
pub struct Waiting {
    /// Oldest first.
    pub items: Vec<HeldItem>,
    /// More were held than are listed.
    pub more: bool,
    pub probation: Vec<OnProbation>,
}

#[derive(Debug, Serialize)]
pub struct HeldItem {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    /// The post itself, or the post a comment is on.
    #[serde(serialize_with = "json::id")]
    pub post: Id,
    #[serde(serialize_with = "json::id")]
    pub topic: Id,
    pub is_comment: bool,
    /// The post's title.
    pub title: String,
    #[serde(serialize_with = "json::id")]
    pub author: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    pub time: u64,
    /// Plain text, cut short.
    pub words: String,
}

#[derive(Debug, Serialize)]
pub struct OnProbation {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    /// Posts that count so far, and how many they need.
    pub counted_posts: usize,
    pub bar: u16,
}

pub fn waiting(store: &JournalStore) -> Waiting {
    let viewer = store.viewer();
    let mut items: Vec<HeldItem> = store
        .state()
        .held_when_made
        .iter()
        .filter(|id| viewer.status(id) == Status::Held)
        .filter_map(|id| held_item(&viewer, id))
        .collect();
    items.sort_by_key(|item| (item.time, item.id));
    let more = items.len() > MAX_LISTED;
    items.truncate(MAX_LISTED);
    Waiting {
        items,
        more,
        probation: on_probation(&viewer),
    }
}

fn held_item(viewer: &Viewer<'_>, id: &Id) -> Option<HeldItem> {
    let (post, is_comment, author, time, words) = match viewer.post(id) {
        Some(post) => (post.id, false, post.author, post.time, post.words),
        None => {
            let comment = viewer.comment(id)?;
            let words = comment.words;
            (comment.post, true, comment.author, comment.time, words)
        }
    };
    let shown = viewer.post(&post)?;
    Some(HeldItem {
        id: *id,
        post,
        topic: shown.topic,
        is_comment,
        title: shown.title,
        author,
        name: name_of(&author),
        sigil: sigil(&author),
        time,
        words: snippet(&words),
    })
}

fn on_probation(viewer: &Viewer<'_>) -> Vec<OnProbation> {
    viewer
        .members()
        .into_iter()
        .filter(|member| member.probation)
        .map(|member| OnProbation {
            id: member.identity,
            name: name_of(&member.identity),
            sigil: sigil(&member.identity),
            counted_posts: member.counted_posts,
            bar: member.bar,
        })
        .collect()
}

fn snippet(words: &str) -> String {
    let mut cut: String = words.chars().take(SNIPPET_CHARS).collect();
    if words.chars().count() > SNIPPET_CHARS {
        cut.push('…');
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snippet_is_cut_at_whole_characters() {
        assert_eq!(snippet("short"), "short");
        let long = "é".repeat(SNIPPET_CHARS + 5);
        let cut = snippet(&long);
        assert_eq!(cut.chars().count(), SNIPPET_CHARS + 1);
        assert!(cut.ends_with('…'));
    }
}
