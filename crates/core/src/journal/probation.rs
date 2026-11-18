//! Probation and graduation (SPEC §6.4): N counted posts, never days.

use std::collections::BTreeSet;

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::members::Member;
use crate::journal::state::JournalState;

impl JournalState {
    /// Has this member graduated, as seen from `past`? Only things after their
    /// current admit count, so coming back means starting over.
    pub fn is_graduated(&self, member: &Member, past: &BTreeSet<Id>) -> bool {
        if member.bar == 0 || self.member_approved(member, past) {
            return true;
        }
        // Getting a role graduates you (SPEC §13.3).
        let start = member.admit.unwrap_or(self.id);
        if self.granted_a_role_after(&member.identity, &start, past) {
            return true;
        }
        let counted = past
            .iter()
            .filter(|id| self.is_counted_post(member, id, past))
            .count();
        counted >= usize::from(member.bar)
    }

    /// A `mod.approve` of the member themselves, after they joined.
    fn member_approved(&self, member: &Member, past: &BTreeSet<Id>) -> bool {
        past.iter().any(|id| {
            let approves_them = matches!(
                self.accepted.get(id).map(|e| &e.facts),
                Some(JournalFacts::ModApprove { target }) if *target == member.identity
            );
            approves_them && self.after_admit(member, id)
        })
    }

    /// Their own post, after they joined, that was approved or needed no approval.
    fn is_counted_post(&self, member: &Member, id: &Id, past: &BTreeSet<Id>) -> bool {
        let Some(entry) = self.accepted.get(id) else {
            return false;
        };
        let is_theirs = entry.author == member.identity
            && matches!(entry.facts, JournalFacts::PostCreate { .. });
        is_theirs
            && self.after_admit(member, id)
            && (self.posts_without_approval.contains(id) || self.is_approved(id, past))
    }

    fn after_admit(&self, member: &Member, id: &Id) -> bool {
        match &member.admit {
            Some(admit) => self.is_before(admit, id),
            None => true,
        }
    }

    /// Is this post or comment held back from display, waiting for a mod?
    pub fn is_held(&self, id: &Id, past: &BTreeSet<Id>) -> bool {
        self.held_when_made.contains(id) && !self.is_approved(id, past)
    }
}
