//! What a journal looks like right now, for the index and the app
//! (SPEC §5, §6, §9.5). Worked out from the state and bodies alone.

use std::collections::{BTreeMap, BTreeSet};

use crate::body::Body;
use crate::cbor::Value;
use crate::fields::optional_text;
use crate::id::Id;
use crate::journal::bodies::Bodies;
use crate::journal::genesis::PostRights;
use crate::journal::reason::ReasonCode;
use crate::journal::role_facts::Role;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

mod content;
mod people;

/// How a post or comment is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Shown,
    /// Waiting for a mod to approve it (probation).
    Held,
    Hidden,
    Pruned,
    Deleted,
}

impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Shown => "shown",
            Status::Held => "held",
            Status::Hidden => "hidden",
            Status::Pruned => "pruned",
            Status::Deleted => "deleted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicView {
    pub id: Id,
    pub title: String,
    pub description: String,
    pub post_rights: PostRights,
    pub archived: bool,
}

/// A post. Title and words are the latest edit's, and empty once the post
/// is deleted or pruned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostView {
    pub id: Id,
    pub topic: Id,
    pub author: Id,
    pub title: String,
    pub words: String,
    pub time: u64,
    /// The latest of the post and its shown comments.
    pub last_activity: u64,
    /// Shown comments only.
    pub comments: usize,
    pub stars: usize,
    pub pin: Option<u16>,
    pub locked: bool,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentView {
    pub id: Id,
    pub post: Id,
    pub author: Id,
    pub words: String,
    pub time: u64,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberView {
    pub identity: Id,
    /// None for a plain member.
    pub role: Option<Role>,
    pub probation: bool,
}

/// One public mod or admin action, for the mod log (SPEC §6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModAction {
    pub id: Id,
    pub who: Id,
    /// The entry type, like "mod.hide"; undoing says so, like "mod.unhide".
    pub action: &'static str,
    pub target: Option<Id>,
    pub reason: Option<ReasonCode>,
    pub time: u64,
}

/// Everything the index holds. Each list is sorted by ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalView {
    pub topics: Vec<TopicView>,
    pub posts: Vec<PostView>,
    pub comments: Vec<CommentView>,
    pub members: Vec<MemberView>,
    pub mod_log: Vec<ModAction>,
}

/// See the journal as it is now. `entries` must include every accepted
/// entry; bodies that are missing just give empty words.
pub fn view_journal(
    state: &JournalState,
    entries: &[SignedEnvelope],
    bodies: &Bodies,
) -> JournalView {
    let seen = Seen::new(state, entries, bodies);
    let comments = content::comments(&seen);
    JournalView {
        topics: people::topics(&seen),
        posts: content::posts(&seen, &comments),
        comments,
        members: people::members(&seen),
        mod_log: people::mod_log(&seen),
    }
}

/// What every part of the view needs to look things up.
struct Seen<'a> {
    state: &'a JournalState,
    all: BTreeSet<Id>,
    envelopes: BTreeMap<Id, &'a SignedEnvelope>,
    bodies: &'a Bodies,
}

impl<'a> Seen<'a> {
    fn new(state: &'a JournalState, entries: &'a [SignedEnvelope], bodies: &'a Bodies) -> Self {
        Seen {
            state,
            all: state.accepted.keys().copied().collect(),
            envelopes: entries.iter().map(|e| (e.id, e)).collect(),
            bodies,
        }
    }

    /// The author's claimed time. Shown, never trusted (SPEC §11).
    fn time(&self, id: &Id) -> u64 {
        self.envelopes.get(id).map_or(0, |e| e.envelope.ts)
    }

    fn words(&self, id: &Id) -> Option<Value> {
        let hash = self.envelopes.get(id)?.envelope.body_hash?;
        let bytes = self.bodies.get(&hash)?;
        Body::decode(bytes).ok().map(|body| body.content)
    }

    /// One text field from an entry's body, if we have it.
    fn text(&self, id: &Id, key: u64) -> Option<String> {
        let words = self.words(id)?;
        optional_text(&words, key)
            .ok()
            .flatten()
            .map(str::to_string)
    }

    /// Of these entries, the one that wins (SPEC §9.4).
    fn latest(&self, ids: &[Id]) -> Option<Id> {
        let changes: Vec<(Id, Id)> = ids.iter().map(|id| (*id, *id)).collect();
        self.state.latest(&changes)
    }
}
