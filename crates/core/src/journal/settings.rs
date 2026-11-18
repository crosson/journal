//! The journal's settings as some entry saw them (SPEC §6.5: knob changes apply going forward only).

use std::collections::BTreeSet;

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::PostRights;
use crate::journal::knobs::{KnobChanges, Knobs};
use crate::journal::members::Member;
use crate::journal::state::JournalState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topic {
    /// The topic ID is the ID of its `topic.create` entry.
    pub id: Id,
    pub post_rights: PostRights,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub knobs: Knobs,
    pub admins: Vec<Id>,
    /// Sorted by topic ID.
    pub topics: Vec<Topic>,
    /// Sorted by identity.
    pub members: Vec<Member>,
    pub mods: Vec<Id>,
}

impl Settings {
    pub fn topic(&self, id: &Id) -> Option<&Topic> {
        self.topics.iter().find(|topic| topic.id == *id)
    }

    pub fn is_admin(&self, identity: &Id) -> bool {
        self.admins.contains(identity)
    }

    pub fn is_mod(&self, identity: &Id) -> bool {
        self.mods.contains(identity)
    }

    /// Mods and admins.
    pub fn can_moderate(&self, identity: &Id) -> bool {
        self.is_admin(identity) || self.is_mod(identity)
    }

    pub fn holds_role(&self, identity: &Id) -> bool {
        self.can_moderate(identity)
    }

    pub fn is_member(&self, identity: &Id) -> bool {
        self.member(identity).is_some()
    }

    pub fn member(&self, identity: &Id) -> Option<&Member> {
        self.members.iter().find(|m| m.identity == *identity)
    }
}

impl JournalState {
    /// Settings as seen by an entry whose causal past is `past`.
    pub fn settings_at(&self, past: &BTreeSet<Id>) -> Settings {
        Settings {
            knobs: self.knobs_at(past),
            admins: self.admins_at(past),
            topics: self.topics_at(past),
            members: self.members_at(past),
            mods: self.mods_at(past),
        }
    }

    /// Settings with every accepted entry counted.
    pub fn current(&self) -> Settings {
        let all: BTreeSet<Id> = self.accepted.keys().copied().collect();
        self.settings_at(&all)
    }

    fn knobs_at(&self, past: &BTreeSet<Id>) -> Knobs {
        let changes: Vec<(Id, KnobChanges)> = past
            .iter()
            .filter_map(|id| match &self.accepted.get(id)?.facts {
                JournalFacts::Knobs(changes) => Some((*id, *changes)),
                _ => None,
            })
            .collect();
        let mut knobs = self.genesis_knobs;
        knobs.protocol = highest_protocol(knobs.protocol, &changes);
        if let Some(v) = self.latest(&pick(&changes, |c| c.admission)) {
            knobs.admission = v;
        }
        if let Some(v) = self.latest(&pick(&changes, |c| c.invite_quota)) {
            knobs.invite_quota = v;
        }
        if let Some(v) = self.latest(&pick(&changes, |c| c.probation_posts)) {
            knobs.probation_posts = v;
        }
        if let Some(v) = self.latest(&pick(&changes, |c| c.probation_approval)) {
            knobs.probation_approval = v;
        }
        if let Some(v) = self.latest(&pick(&changes, |c| c.post_max_bytes)) {
            knobs.post_max_bytes = v;
        }
        if let Some(v) = self.latest(&pick(&changes, |c| c.archive_warn_bytes)) {
            knobs.archive_warn_bytes = v;
        }
        knobs
    }

    fn topics_at(&self, past: &BTreeSet<Id>) -> Vec<Topic> {
        let mut topics = Vec::new();
        for id in past {
            let Some(entry) = self.accepted.get(id) else {
                continue;
            };
            if let JournalFacts::TopicCreate { post_rights } = entry.facts {
                topics.push(self.topic_at(*id, post_rights, past));
            }
        }
        topics
    }

    /// Apply the updates to one topic, each field on its own.
    fn topic_at(&self, id: Id, post_rights: PostRights, past: &BTreeSet<Id>) -> Topic {
        let mut rights_changes = Vec::new();
        let mut archived_changes = Vec::new();
        for update_id in past {
            let Some(entry) = self.accepted.get(update_id) else {
                continue;
            };
            if let JournalFacts::TopicUpdate {
                topic,
                post_rights,
                archived,
            } = entry.facts
            {
                if topic != id {
                    continue;
                }
                if let Some(rights) = post_rights {
                    rights_changes.push((*update_id, rights));
                }
                if let Some(archived) = archived {
                    archived_changes.push((*update_id, archived));
                }
            }
        }
        Topic {
            id,
            post_rights: self.latest(&rights_changes).unwrap_or(post_rights),
            archived: self.latest(&archived_changes).unwrap_or(false),
        }
    }
}

/// Levels only go up one at a time, so the highest one seen is the level.
pub fn highest_protocol(genesis: u16, changes: &[(Id, KnobChanges)]) -> u16 {
    changes
        .iter()
        .filter_map(|(_, c)| c.protocol)
        .fold(genesis, u16::max)
}

fn pick<T>(changes: &[(Id, KnobChanges)], get: impl Fn(&KnobChanges) -> Option<T>) -> Vec<(Id, T)> {
    changes
        .iter()
        .filter_map(|(id, c)| get(c).map(|v| (*id, v)))
        .collect()
}
