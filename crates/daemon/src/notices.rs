//! Notifications, worked out on this machine from the journal itself
//! (SPEC §12.1). Nothing is stored or synced: each look scans what we hold
//! for entries that concern you.

use std::collections::BTreeSet;

use journal_core::Id;
use journal_core::display::{Sigil, sigil};
use journal_core::journal::{JournalFacts, Status, Viewer};
use journal_store::JournalStore;
use serde::{Deserialize, Serialize};

use crate::json;
use crate::mutes::Muted;
use crate::read::name_of;

/// The most notices shown at once, newest first.
pub const MAX_NOTICES: usize = 200;

/// How much you want to hear about (SPEC §12.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    /// Every new post and comment, as well as what concerns you.
    All,
    /// What concerns you: replies, quotes, mentions, mod actions, and the
    /// rest of the list. Watched posts too.
    #[default]
    RepliesAndMentions,
    None,
}

/// One thing that happened that concerns you.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// The entry that caused it.
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    /// "reply", "quote", "mention", "mod", "joined", "approved", "role",
    /// "archived", "watched", "activity", or for mods "bad-post" and
    /// "stolen-key".
    pub kind: &'static str,
    #[serde(serialize_with = "json::id")]
    pub who: Id,
    pub who_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub who_sigil: Sigil,
    /// The post to open, if there is one.
    #[serde(serialize_with = "json::optional_id")]
    pub post: Option<Id>,
    #[serde(serialize_with = "json::optional_id")]
    pub topic: Option<Id>,
    /// The post's title, if it is shown.
    pub title: String,
    /// For mod actions: "hide", "unhide", "prune", "lock", "unlock", "move".
    pub action: Option<&'static str>,
    /// The reason a mod gave, like "spam".
    pub reason: Option<&'static str>,
    /// For roles: "admin" or "mod".
    pub role: Option<&'static str>,
    /// For a bad post: what is wrong with it.
    pub problem: Option<String>,
    pub time: u64,
}

/// What we know while looking.
struct Look<'a> {
    store: &'a JournalStore,
    viewer: Viewer<'a>,
    me: Id,
    watched: &'a BTreeSet<Id>,
    level: NotifyLevel,
}

/// Your notices, newest first by claimed time capped at `now` (SPEC §11).
pub fn notices(
    store: &JournalStore,
    me: &Id,
    watched: &BTreeSet<Id>,
    level: NotifyLevel,
    muted: &Muted,
    now: u64,
) -> Vec<Notice> {
    if level == NotifyLevel::None {
        return Vec::new();
    }
    let look = Look {
        store,
        viewer: store.viewer(),
        me: *me,
        watched,
        level,
    };
    let mut found: Vec<Notice> = store
        .state()
        .accepted
        .iter()
        .filter(|(_, entry)| entry.author != *me)
        .filter(|(_, entry)| !muted.people.contains(&entry.author))
        .filter_map(|(id, entry)| look.notice(id, entry.author, &entry.facts))
        .filter(|notice| notice.post.is_none_or(|post| !muted.posts.contains(&post)))
        .collect();
    if store.state().current().can_moderate(me) {
        found.extend(look.proofs());
    }
    found.sort_by(|a, b| b.time.min(now).cmp(&a.time.min(now)).then(a.id.cmp(&b.id)));
    found.truncate(MAX_NOTICES);
    found
}

impl Look<'_> {
    fn notice(&self, id: &Id, who: Id, facts: &JournalFacts) -> Option<Notice> {
        match facts {
            JournalFacts::CommentCreate { post } => self.comment(id, who, post),
            JournalFacts::PostCreate { .. } => self.post(id, who),
            JournalFacts::ContentEdit { target } => self.edit(id, who, target),
            JournalFacts::ModHide {
                target,
                hidden,
                reason,
            } => {
                let action = if *hidden { "hide" } else { "unhide" };
                self.mod_action(id, who, target, action, reason.map(|r| r.name()))
            }
            JournalFacts::ModPrune { target, reason } => {
                self.mod_action(id, who, target, "prune", Some(reason.name()))
            }
            JournalFacts::ModLock {
                post,
                locked,
                reason,
            } => {
                let action = if *locked { "lock" } else { "unlock" };
                self.mod_action(id, who, post, action, reason.map(|r| r.name()))
            }
            JournalFacts::ModMove { post, reason, .. } => {
                self.mod_action(id, who, post, "move", Some(reason.name()))
            }
            JournalFacts::MemberAdmit {
                invite: Some(proof),
            } => self
                .is_mine(&proof.invite)
                .then(|| self.make(id, who, "joined", None)),
            JournalFacts::ModApprove { target } => (*target == self.me || self.is_mine(target))
                .then(|| self.make(id, who, "approved", self.post_of(target))),
            JournalFacts::RoleGrant { target, role, .. } if *target == self.me => {
                let mut notice = self.make(id, who, "role", None);
                notice.role = Some(role.name());
                Some(notice)
            }
            JournalFacts::Archive { .. } => Some(self.make(id, who, "archived", None)),
            _ => None,
        }
    }

    /// A shown comment: a mention, a quote of yours, a reply to your post,
    /// a comment on a post you watch, or just activity.
    fn comment(&self, id: &Id, who: Id, post: &Id) -> Option<Notice> {
        if self.viewer.status(id) != Status::Shown {
            return None;
        }
        let quotes = self
            .viewer
            .comment(id)
            .map(|c| c.quotes)
            .unwrap_or_default();
        let kind = if self.viewer.mentions(id).contains(&self.me) {
            "mention"
        } else if quotes.iter().any(|quoted| self.is_mine(quoted)) {
            "quote"
        } else if self.is_mine(post) {
            "reply"
        } else if self.watched.contains(post) {
            "watched"
        } else if self.level == NotifyLevel::All {
            "activity"
        } else {
            return None;
        };
        Some(self.make(id, who, kind, Some(*post)))
    }

    fn post(&self, id: &Id, who: Id) -> Option<Notice> {
        if self.viewer.status(id) != Status::Shown {
            return None;
        }
        let kind = if self.viewer.mentions(id).contains(&self.me) {
            "mention"
        } else if self.level == NotifyLevel::All {
            "activity"
        } else {
            return None;
        };
        Some(self.make(id, who, kind, Some(*id)))
    }

    /// Edits don't notify again: only a mention the first version lacked.
    fn edit(&self, id: &Id, who: Id, target: &Id) -> Option<Notice> {
        let new = self.viewer.mentions(id).contains(&self.me)
            && !self.viewer.mentions(target).contains(&self.me);
        let shown = self.viewer.status(target) == Status::Shown;
        (new && shown).then(|| self.make(id, who, "mention", self.post_of(target)))
    }

    /// A mod acting on your post or comment, with the reason (no silent
    /// moderation).
    fn mod_action(
        &self,
        id: &Id,
        who: Id,
        target: &Id,
        action: &'static str,
        reason: Option<&'static str>,
    ) -> Option<Notice> {
        if !self.is_mine(target) {
            return None;
        }
        let mut notice = self.make(id, who, "mod", self.post_of(target));
        notice.action = Some(action);
        notice.reason = reason;
        Some(notice)
    }

    /// Proof that a device misbehaved, for mods (SPEC §9.2, §9.7). It
    /// points at the device, not the person: the key may be stolen.
    fn proofs(&self) -> Vec<Notice> {
        let state = self.store.state();
        let mut found = Vec::new();
        for proof in &state.bad_bodies {
            if let Some(mut notice) = self.proof_notice(&proof.entry, "bad-post") {
                notice.problem = Some(proof.reason.to_string());
                found.push(notice);
            }
        }
        for fork in &state.forks {
            if let Some(first) = fork.entries.first() {
                found.extend(self.proof_notice(first, "stolen-key"));
            }
        }
        found
    }

    fn proof_notice(&self, entry: &Id, kind: &'static str) -> Option<Notice> {
        let who = self.store.envelope(entry)?.envelope.author?;
        Some(self.make(entry, who, kind, None))
    }

    fn is_mine(&self, entry: &Id) -> bool {
        let state = self.store.state();
        state
            .accepted
            .get(entry)
            .is_some_and(|e| e.author == self.me)
    }

    /// The post an entry is about: itself, or the post a comment is on.
    fn post_of(&self, entry: &Id) -> Option<Id> {
        match &self.store.state().accepted.get(entry)?.facts {
            JournalFacts::PostCreate { .. } => Some(*entry),
            JournalFacts::CommentCreate { post } => Some(*post),
            _ => None,
        }
    }

    fn make(&self, id: &Id, who: Id, kind: &'static str, post: Option<Id>) -> Notice {
        let shown = post.and_then(|post| self.viewer.post(&post));
        let title = match &shown {
            Some(found) if found.status == Status::Shown => found.title.clone(),
            _ => String::new(),
        };
        Notice {
            id: *id,
            kind,
            who,
            who_name: name_of(&who),
            who_sigil: sigil(&who),
            post,
            topic: shown.map(|found| found.topic),
            title,
            action: None,
            reason: None,
            role: None,
            problem: None,
            time: self.store.envelope(id).map_or(0, |e| e.envelope.ts),
        }
    }
}
