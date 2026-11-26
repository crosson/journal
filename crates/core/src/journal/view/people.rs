//! Topics, members, and the mod log as shown.

use crate::fields::optional_uint;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::members::Member;
use crate::journal::reason::ReasonCode;
use crate::journal::role_facts::Role;
use crate::registry::topic_words_key;

use super::{MemberView, ModAction, TopicView, Viewer};

impl Viewer<'_> {
    /// Every topic the journal has now, in ID order.
    pub fn topic_ids(&self) -> Vec<Id> {
        self.settings.topics.iter().map(|topic| topic.id).collect()
    }

    /// One topic, or None if the journal doesn't have it now.
    pub fn topic(&self, id: &Id) -> Option<TopicView> {
        let topic = self.settings.topics.iter().find(|t| t.id == *id)?;
        Some(TopicView {
            id: topic.id,
            title: self.topic_text(id, topic_words_key::TITLE),
            description: self.topic_text(id, topic_words_key::DESCRIPTION),
            post_rights: topic.post_rights,
            archived: topic.archived,
            order: self.topic_order(id),
        })
    }

    /// The latest update that set the order, or what the topic was made
    /// with. Checked words always fit in a u16 (SPEC §13.3).
    fn topic_order(&self, topic: &Id) -> u16 {
        let order_of = |entry: &Id| {
            let words = self.words(entry)?;
            let number = optional_uint(&words, topic_words_key::ORDER).ok()??;
            u16::try_from(number).ok()
        };
        let updates: Vec<Id> = self
            .pointing(topic, |f| matches!(f, JournalFacts::TopicUpdate { .. }))
            .into_iter()
            .filter(|update| order_of(update).is_some())
            .collect();
        let from = self.latest(&updates).unwrap_or(*topic);
        order_of(&from).unwrap_or(0)
    }

    /// The latest update that set this field, or what the topic was made with.
    fn topic_text(&self, topic: &Id, key: u64) -> String {
        let updates: Vec<Id> = self
            .pointing(topic, |f| matches!(f, JournalFacts::TopicUpdate { .. }))
            .into_iter()
            .filter(|update| self.text(update, key).is_some())
            .collect();
        let from = self.latest(&updates).unwrap_or(*topic);
        self.text(&from, key).unwrap_or_default()
    }

    /// Every member now, in ID order.
    pub fn members(&self) -> Vec<MemberView> {
        self.settings
            .members
            .iter()
            .map(|member| self.member_row(member))
            .collect()
    }

    /// One member, or None if they aren't a member now.
    pub fn member(&self, identity: &Id) -> Option<MemberView> {
        let member = self
            .settings
            .members
            .iter()
            .find(|m| m.identity == *identity)?;
        Some(self.member_row(member))
    }

    fn member_row(&self, member: &Member) -> MemberView {
        let identity = &member.identity;
        let role = if self.settings.is_admin(identity) {
            Some(Role::Admin)
        } else if self.settings.is_mod(identity) {
            Some(Role::Mod)
        } else {
            None
        };
        let counted_posts = match member.graduated {
            true => 0,
            false => self.state.counted_posts(member, &self.all),
        };
        MemberView {
            identity: *identity,
            role,
            probation: !member.graduated,
            counted_posts,
            bar: member.bar,
        }
    }

    /// One mod log line, or None if `id` isn't an accepted mod action.
    pub fn mod_action(&self, id: &Id) -> Option<ModAction> {
        let accepted = self.state.accepted.get(id)?;
        let (target, reason) = mod_target(&accepted.facts)?;
        Some(ModAction {
            id: *id,
            who: accepted.author,
            action: action_name(&accepted.facts),
            target: Some(target),
            reason,
            time: self.time(id),
        })
    }
}

pub(super) fn is_mod_action(facts: &JournalFacts) -> bool {
    mod_target(facts).is_some()
}

/// The entry type, except undo entries say what they undo, so the log
/// never shows an unhide as a second hide.
fn action_name(facts: &JournalFacts) -> &'static str {
    match facts {
        JournalFacts::ModHide { hidden: false, .. } => "mod.unhide",
        JournalFacts::ModPin { position: None, .. } => "mod.unpin",
        JournalFacts::ModLock { locked: false, .. } => "mod.unlock",
        other => other.entry_type(),
    }
}

/// What a mod or admin action points at, and why. None if it isn't one.
fn mod_target(facts: &JournalFacts) -> Option<(Id, Option<ReasonCode>)> {
    match facts {
        JournalFacts::ModApprove { target } => Some((*target, None)),
        JournalFacts::ModPin { post, reason, .. } | JournalFacts::ModLock { post, reason, .. } => {
            Some((*post, *reason))
        }
        JournalFacts::ModMove { post, reason, .. } => Some((*post, Some(*reason))),
        JournalFacts::ModHide { target, reason, .. } => Some((*target, *reason)),
        JournalFacts::ModPrune { target, reason } => Some((*target, Some(*reason))),
        JournalFacts::MemberRevoke { target, reason, .. } => Some((*target, Some(*reason))),
        JournalFacts::RoleGrant { target, .. } => Some((*target, None)),
        JournalFacts::RoleRevoke { target, reason, .. } => Some((*target, *reason)),
        JournalFacts::InviteRevoke { invite, reason } => Some((*invite, *reason)),
        _ => None,
    }
}
