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
    /// Off probation, as seen from the same past (SPEC §6.4).
    pub graduated: bool,
}

impl JournalState {
    /// Members as seen by an entry whose causal past is `past`. Sorted by identity.
    pub fn members_at(&self, past: &BTreeSet<Id>) -> Vec<Member> {
        let mut members = Vec::new();
        for identity in &self.genesis_admins {
            if !self.removed_after(identity, &self.id, past) {
                members.push(Member {
                    identity: *identity,
                    admit: None,
                    invite: None,
                    bar: 0,
                    graduated: true,
                });
            }
        }
        // `past` is sorted, so if someone has two admits, the lower ID counts.
        for id in past {
            let Some(info) = self.admits.get(id) else {
                continue;
            };
            let counts = !info.needs_approval || self.is_approved(id, past);
            let known = members.iter().any(|m: &Member| m.identity == info.identity);
            if counts && !known && !self.removed_after(&info.identity, id, past) {
                members.push(Member {
                    identity: info.identity,
                    admit: Some(*id),
                    invite: info.invite,
                    bar: info.bar,
                    graduated: false,
                });
            }
        }
        let graduated: Vec<bool> = members.iter().map(|m| self.is_graduated(m, past)).collect();
        for (member, done) in members.iter_mut().zip(graduated) {
            member.graduated = done;
        }
        members.sort_by_key(|m| m.identity);
        members
    }

    /// Genesis admins who have not left. Role grants come in Step 3.5.
    pub fn admins_at(&self, past: &BTreeSet<Id>) -> Vec<Id> {
        self.genesis_admins
            .iter()
            .filter(|admin| !self.ever_removed(admin, past))
            .copied()
            .collect()
    }

    /// Did a removal in `past` that had seen `start` remove `identity`?
    /// `start` is the admit (or genesis) that made them a member.
    fn removed_after(&self, identity: &Id, start: &Id, past: &BTreeSet<Id>) -> bool {
        self.removals_in(past)
            .any(|(removal, removed)| removed.contains(identity) && self.is_before(start, removal))
    }

    /// Was `identity` revoked or did they leave, at any point in `past`?
    pub fn ever_removed(&self, identity: &Id, past: &BTreeSet<Id>) -> bool {
        self.removals_in(past)
            .any(|(_, removed)| removed.contains(identity))
    }

    fn removals_in<'a>(
        &'a self,
        past: &'a BTreeSet<Id>,
    ) -> impl Iterator<Item = (&'a Id, &'a Vec<Id>)> + 'a {
        past.iter()
            .filter_map(|id| self.removals.get(id).map(|removed| (id, removed)))
    }

    /// Is this invite revoked in `past`, by `invite.revoke` or by removing
    /// its creator after the invite was made (SPEC §6.6)?
    pub fn invite_revoked(&self, invite: &Id, past: &BTreeSet<Id>) -> bool {
        let revoked_directly = past.iter().any(|id| {
            matches!(
                self.accepted.get(id).map(|e| &e.facts),
                Some(JournalFacts::InviteRevoke { invite: i, .. }) if i == invite
            )
        });
        let Some(creator) = self.accepted.get(invite).map(|e| e.author) else {
            return revoked_directly;
        };
        revoked_directly || self.removed_after(&creator, invite, past)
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
