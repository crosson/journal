//! Posts and comments as shown.

use std::collections::BTreeMap;

use crate::id::Id;
use crate::journal::bodies::{Removal, removal};
use crate::journal::facts::JournalFacts;
use crate::registry::{comment_words_key, edit_words_key, post_words_key};

use super::{CommentView, PostView, Seen, Status};

pub(super) fn comments(seen: &Seen) -> Vec<CommentView> {
    let edits = edits_by_target(seen);
    let mut list = Vec::new();
    for (id, accepted) in &seen.state.accepted {
        let JournalFacts::CommentCreate { post } = &accepted.facts else {
            continue;
        };
        let status = status(seen, id);
        let words = match status {
            Status::Deleted | Status::Pruned => String::new(),
            _ => latest_words(seen, id, comment_words_key::BODY, edits.get(id)),
        };
        list.push(CommentView {
            id: *id,
            post: *post,
            author: accepted.author,
            words,
            time: seen.time(id),
            status,
        });
    }
    list
}

pub(super) fn posts(seen: &Seen, comments: &[CommentView]) -> Vec<PostView> {
    let edits = edits_by_target(seen);
    let mut list = Vec::new();
    for (id, accepted) in &seen.state.accepted {
        let JournalFacts::PostCreate { topic } = &accepted.facts else {
            continue;
        };
        let shown: Vec<&CommentView> = comments
            .iter()
            .filter(|c| c.post == *id && c.status == Status::Shown)
            .collect();
        let time = seen.time(id);
        let status = status(seen, id);
        let gone = matches!(status, Status::Deleted | Status::Pruned);
        let post_edits = edits.get(id);
        list.push(PostView {
            id: *id,
            topic: seen.state.post_topic(id, &seen.all).unwrap_or(*topic),
            author: accepted.author,
            title: if gone {
                String::new()
            } else {
                latest_title(seen, id, post_edits)
            },
            words: if gone {
                String::new()
            } else {
                latest_words(seen, id, post_words_key::BODY, post_edits)
            },
            time,
            last_activity: shown.iter().map(|c| c.time).fold(time, u64::max),
            comments: shown.len(),
            stars: seen.state.star_count(id, &seen.all),
            pin: seen.state.pin_position(id, &seen.all),
            locked: seen.state.is_locked(id, &seen.all),
            status,
        });
    }
    list
}

/// Deleted beats pruned beats hidden beats held (SPEC §9.5).
fn status(seen: &Seen, id: &Id) -> Status {
    match removal(seen.state, id, &seen.all) {
        Some(Removal::Deleted) => Status::Deleted,
        Some(Removal::Pruned) => Status::Pruned,
        None if seen.state.is_hidden(id, &seen.all) => Status::Hidden,
        None if seen.state.is_held(id, &seen.all) => Status::Held,
        None => Status::Shown,
    }
}

/// Accepted edits of each post or comment.
fn edits_by_target(seen: &Seen) -> BTreeMap<Id, Vec<Id>> {
    let mut edits: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
    for (id, accepted) in &seen.state.accepted {
        if let JournalFacts::ContentEdit { target } = &accepted.facts {
            edits.entry(*target).or_default().push(*id);
        }
    }
    edits
}

/// The latest edit's words, or the original's if never edited.
fn latest_words(seen: &Seen, id: &Id, original_key: u64, edits: Option<&Vec<Id>>) -> String {
    let latest = edits.and_then(|list| seen.latest(list));
    let text = match latest {
        Some(edit) => seen.text(&edit, edit_words_key::BODY),
        None => seen.text(id, original_key),
    };
    text.unwrap_or_default()
}

/// The latest edit that changed the title, or the original title.
fn latest_title(seen: &Seen, post: &Id, edits: Option<&Vec<Id>>) -> String {
    let titled: Vec<Id> = edits
        .into_iter()
        .flatten()
        .filter(|edit| seen.text(edit, edit_words_key::TITLE).is_some())
        .copied()
        .collect();
    let text = match seen.latest(&titled) {
        Some(edit) => seen.text(&edit, edit_words_key::TITLE),
        None => seen.text(post, post_words_key::TITLE),
    };
    text.unwrap_or_default()
}
