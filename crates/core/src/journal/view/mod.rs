//! What a journal looks like right now, for the index and the app
//! (SPEC §5, §6, §9.5). Worked out from the state and bodies alone.

use std::collections::BTreeMap;

use crate::body::Body;
use crate::cbor::Value;
use crate::fields::optional_text;
use crate::id::Id;
use crate::journal::bodies::Bodies;
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::PostRights;
use crate::journal::past::Past;
use crate::journal::reason::ReasonCode;
use crate::journal::role_facts::Role;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

mod content;
mod people;
mod touched;

pub use touched::Touched;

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
    /// Where it goes in the topic list, lowest first.
    pub order: u16,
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
    /// Comments this one quotes, by ID (SPEC §5). Empty once removed.
    pub quotes: Vec<Id>,
    pub time: u64,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberView {
    pub identity: Id,
    /// None for a plain member.
    pub role: Option<Role>,
    pub probation: bool,
    /// On probation: posts that count so far, and how many they need.
    pub counted_posts: usize,
    pub bar: u16,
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
    /// Set once the journal is archived: it is read-only (SPEC §7.2).
    pub archived: Option<ArchiveView>,
}

/// The archive that froze this journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveView {
    pub entry: Id,
    /// The journal it continues in, if any.
    pub successor: Option<Id>,
    /// The successor's last snapshot part, as the quorum approved it.
    pub snapshot: Option<Id>,
    /// Claimed time, for display only.
    pub ts: u64,
}

/// See the journal as it is now. `entries` must include every accepted
/// entry; bodies that are missing just give empty words.
pub fn view_journal(
    state: &JournalState,
    entries: &[SignedEnvelope],
    bodies: &Bodies,
) -> JournalView {
    let by_id: BTreeMap<Id, SignedEnvelope> = entries.iter().map(|e| (e.id, e.clone())).collect();
    Viewer::new(state, &by_id, bodies).view()
}

impl Viewer<'_> {
    /// The whole view.
    pub fn view(&self) -> JournalView {
        let viewer = self;
        JournalView {
            topics: viewer
                .topic_ids()
                .iter()
                .filter_map(|id| viewer.topic(id))
                .collect(),
            posts: viewer
                .ids_of(|f| matches!(f, JournalFacts::PostCreate { .. }))
                .iter()
                .filter_map(|id| viewer.post(id))
                .collect(),
            comments: viewer
                .ids_of(|f| matches!(f, JournalFacts::CommentCreate { .. }))
                .iter()
                .filter_map(|id| viewer.comment(id))
                .collect(),
            members: viewer.members(),
            mod_log: viewer
                .ids_of(people::is_mod_action)
                .iter()
                .filter_map(|id| viewer.mod_action(id))
                .collect(),
            archived: viewer.archived(),
        }
    }

    /// This journal's own archive, if it has one. A fork's inherited
    /// archive doesn't count.
    pub fn archived(&self) -> Option<ArchiveView> {
        self.state.accepted.iter().find_map(|(id, entry)| {
            let JournalFacts::Archive {
                successor,
                snapshot,
                ..
            } = &entry.facts
            else {
                return None;
            };
            if !self.state.is_own(id) {
                return None;
            }
            Some(ArchiveView {
                entry: *id,
                successor: *successor,
                snapshot: *snapshot,
                ts: self.envelopes.get(id).map_or(0, |e| e.envelope.ts),
            })
        })
    }
}

/// Builds one row of the view at a time, so the index can redo only the
/// rows a new entry touched.
pub struct Viewer<'a> {
    state: &'a JournalState,
    all: Past,
    settings: Settings,
    envelopes: &'a BTreeMap<Id, SignedEnvelope>,
    bodies: &'a Bodies,
}

impl<'a> Viewer<'a> {
    /// `envelopes` must include every accepted entry, by ID. A checker
    /// keeps one, so a change need not build it again.
    pub fn new(
        state: &'a JournalState,
        envelopes: &'a BTreeMap<Id, SignedEnvelope>,
        bodies: &'a Bodies,
    ) -> Self {
        let all = state.everything();
        Viewer {
            state,
            settings: state.settings_at(&all),
            all,
            envelopes,
            bodies,
        }
    }

    /// Accepted entries whose facts match, in ID order.
    fn ids_of(&self, wanted: impl Fn(&JournalFacts) -> bool) -> Vec<Id> {
        self.state
            .accepted
            .iter()
            .filter(|(_, accepted)| wanted(&accepted.facts))
            .map(|(id, _)| *id)
            .collect()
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

    /// Accepted entries pointing at `target` whose facts match, in ID order.
    fn pointing(&self, target: &Id, wanted: impl Fn(&JournalFacts) -> bool) -> Vec<Id> {
        self.state
            .pointing_in(*target, &self.all)
            .filter(|(_, accepted)| wanted(&accepted.facts))
            .map(|(id, _)| id)
            .collect()
    }
}
