//! Who is a member, as some entry saw it (SPEC §6.4, §6.6).

use std::collections::BTreeSet;

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::state::JournalState;

/// What we learned about an admit when we accepted it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdmitInfo {
    pub identity: Id,
    pub invite: Option<Id>,
    /// A join request in approval mode: a member only once a mod approves it.
    pub needs_approval: bool,
    /// Approved posts needed to graduate: the knob when they joined (SPEC §6.4).
    pub bar: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub identity: Id,
    /// None for the founder and genesis admins, the roots of the invite tree.
    pub admit: Option<Id>,
    pub invite: Option<Id>,
    pub bar: u16,
}

impl JournalState {
    /// Members as seen by an entry whose causal past is `past`. Sorted by identity.
    pub fn members_at(&self, past: &BTreeSet<Id>) -> Vec<Member> {
        let mut members: Vec<Member> = self
            .genesis_admins
            .iter()
            .map(|identity| Member {
                identity: *identity,
                admit: None,
                invite: None,
                bar: 0,
            })
            .collect();
        // `past` is sorted, so if someone has two admits, the lower ID counts.
        for id in past {
            let Some(info) = self.admits.get(id) else {
                continue;
            };
            let counts = !info.needs_approval || self.is_approved(id, past);
            let known = members.iter().any(|m| m.identity == info.identity);
            if counts && !known {
                members.push(Member {
                    identity: info.identity,
                    admit: Some(*id),
                    invite: info.invite,
                    bar: info.bar,
                });
            }
        }
        members.sort_by_key(|m| m.identity);
        members
    }

    /// Is there a `mod.approve` of `target` in `past`?
    pub fn is_approved(&self, target: &Id, past: &BTreeSet<Id>) -> bool {
        past.iter().any(|id| {
            matches!(
                self.accepted.get(id).map(|e| &e.facts),
                Some(JournalFacts::ModApprove { target: t }) if t == target
            )
        })
    }

    /// Invite seats `author` has used in `past`: the sum of their invites' uses.
    pub fn seats_used(&self, author: &Id, past: &BTreeSet<Id>) -> u64 {
        past.iter()
            .filter_map(|id| self.accepted.get(id))
            .filter(|e| e.author == *author)
            .filter_map(|e| match e.facts {
                JournalFacts::InviteCreate { uses, .. } => Some(u64::from(uses)),
                _ => None,
            })
            .sum()
    }

    /// How many admits in `past` used this invite.
    pub fn invite_uses(&self, invite: &Id, past: &BTreeSet<Id>) -> u64 {
        let count = past
            .iter()
            .filter(|id| {
                self.admits
                    .get(id)
                    .is_some_and(|info| info.invite == Some(*invite))
            })
            .count();
        u64::try_from(count).unwrap_or(u64::MAX)
    }
}
