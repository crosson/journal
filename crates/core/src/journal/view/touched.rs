//! Which rows of the view a batch of new entries may have changed, so the
//! index redoes only those. When unsure, say everything.

use std::collections::{BTreeMap, BTreeSet};

use crate::id::Id;
use crate::journal::checker::Changes;
use crate::journal::facts::JournalFacts;
use crate::journal::index::points_at;

use super::{MemberView, Viewer};

/// Rows to build again. A row that no longer exists gets removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Touched {
    Everything,
    Rows {
        /// Posts, comments, and mod log lines, by entry ID.
        entries: BTreeSet<Id>,
        members: BTreeSet<Id>,
        topics: BTreeSet<Id>,
    },
}

impl Touched {
    /// True if no row changed.
    pub fn is_empty(&self) -> bool {
        match self {
            Touched::Everything => false,
            Touched::Rows {
                entries,
                members,
                topics,
            } => entries.is_empty() && members.is_empty() && topics.is_empty(),
        }
    }
}

impl Viewer<'_> {
    /// The rows these changes touched. `members_before` is the member list
    /// as it was before them.
    pub fn touched(&self, changes: &Changes, members_before: &[MemberView]) -> Touched {
        let added = match changes {
            Changes::Everything => return Touched::Everything,
            Changes::Added(added) => added,
        };
        let mut entries = BTreeSet::new();
        let mut topics = BTreeSet::new();
        let mut people = self.changed_members(members_before);
        for id in added {
            let Some(accepted) = self.state.accepted.get(id) else {
                continue;
            };
            match &accepted.facts {
                JournalFacts::Genesis { .. }
                | JournalFacts::Knobs(_)
                | JournalFacts::Archive { .. }
                | JournalFacts::Snapshot(_) => {
                    return Touched::Everything;
                }
                JournalFacts::TopicCreate { .. } => {
                    topics.insert(*id);
                }
                JournalFacts::TopicUpdate { topic, .. } => {
                    topics.insert(*topic);
                }
                // Removed and let back in within one batch, their row may
                // look the same; their content may not.
                JournalFacts::MemberAdmit { .. } => {
                    people.insert(accepted.author);
                }
                // Whoever these change shows up in `changed_members`.
                JournalFacts::MemberRevoke { .. }
                | JournalFacts::MemberLeave { .. }
                | JournalFacts::RoleGrant { .. }
                | JournalFacts::RoleRevoke { .. }
                | JournalFacts::ModApprove { .. }
                | JournalFacts::InviteCreate { .. }
                | JournalFacts::InviteRevoke { .. }
                | JournalFacts::PostCreate { .. }
                | JournalFacts::CommentCreate { .. }
                | JournalFacts::ContentEdit { .. }
                | JournalFacts::StarSet { .. }
                | JournalFacts::ContentDelete { .. }
                | JournalFacts::ModPin { .. }
                | JournalFacts::ModLock { .. }
                | JournalFacts::ModMove { .. }
                | JournalFacts::ModHide { .. }
                | JournalFacts::ModPrune { .. } => {}
                // Proposals show on no page the index keeps.
                JournalFacts::QuorumPropose { .. }
                | JournalFacts::QuorumApprove { .. }
                | JournalFacts::QuorumCancel { .. } => continue,
            }
            self.add_with_owners(*id, &mut entries);
        }
        if !people.is_empty() {
            for (id, accepted) in &self.state.accepted {
                if people.contains(&accepted.author) {
                    self.add_with_owners(*id, &mut entries);
                }
            }
        }
        Touched::Rows {
            entries,
            members: people,
            topics,
        }
    }

    /// Members who came, went, or whose row changed.
    fn changed_members(&self, before: &[MemberView]) -> BTreeSet<Id> {
        let now: BTreeMap<Id, MemberView> = self
            .members()
            .into_iter()
            .map(|member| (member.identity, member))
            .collect();
        let mut changed = BTreeSet::new();
        for old in before {
            if now.get(&old.identity) != Some(old) {
                changed.insert(old.identity);
            }
        }
        let before: BTreeSet<Id> = before.iter().map(|m| m.identity).collect();
        changed.extend(now.keys().filter(|id| !before.contains(id)));
        changed
    }

    /// The entry, what it acts on, what that acts on, and so on: a hidden
    /// comment changes its post's comment count.
    fn add_with_owners(&self, id: Id, entries: &mut BTreeSet<Id>) {
        let mut next = Some(id);
        while let Some(id) = next {
            if !entries.insert(id) {
                return;
            }
            next = self
                .state
                .accepted
                .get(&id)
                .and_then(|accepted| points_at(&accepted.facts));
        }
    }
}
