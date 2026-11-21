//! Who is a member, as some entry saw it (SPEC §6.4, §6.6).

use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::role_facts::Role;
use crate::journal::state::JournalState;
use crate::registry::INVITE_CREATE;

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
    /// None for the roots of the invite tree (see `Root`). For someone a
    /// successor's snapshot brought along, its last part.
    pub admit: Option<Id>,
    pub invite: Option<Id>,
    /// Who invited them, when a snapshot says so (there is no invite entry).
    pub invited_by: Option<Id>,
    pub bar: u16,
    /// Off probation, as seen from the same past (SPEC §6.4).
    pub graduated: bool,
}

impl JournalState {
    /// Members as seen by an entry whose causal past is `past`. Sorted by identity.
    pub fn members_at(&self, past: &Past) -> Vec<Member> {
        let mut members = Vec::new();
        for root in &self.roots {
            let known = members.iter().any(|m: &Member| m.identity == root.identity);
            if !known && !self.removed_after(&root.identity, &root.genesis, past) {
                members.push(Member {
                    identity: root.identity,
                    admit: None,
                    invite: None,
                    invited_by: None,
                    bar: 0,
                    graduated: true,
                });
            }
        }
        self.add_snapshot_members(&mut members, past);
        // Admits are sorted, so if someone has two, the lower ID counts.
        for (id, info) in self.admits.iter().filter(|(id, _)| self.in_past(past, id)) {
            let counts = !info.needs_approval || self.is_approved(id, past);
            let known = members.iter().any(|m: &Member| m.identity == info.identity);
            if counts && !known && !self.removed_after(&info.identity, id, past) {
                members.push(Member {
                    identity: info.identity,
                    admit: Some(*id),
                    invite: info.invite,
                    invited_by: None,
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

    /// Members a successor's snapshot brought along (SPEC §7.3). Those on
    /// probation keep the posts they still need, counted from here.
    fn add_snapshot_members(&self, members: &mut Vec<Member>, past: &Past) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if !self.in_past(past, &snapshot.end) {
            return;
        }
        for listed in &snapshot.members {
            let known = members.iter().any(|m| m.identity == listed.identity);
            if !known && !self.removed_after(&listed.identity, &snapshot.end, past) {
                members.push(Member {
                    identity: listed.identity,
                    admit: Some(snapshot.end),
                    invite: None,
                    invited_by: listed.invited_by,
                    bar: listed.needs.unwrap_or(0),
                    graduated: false,
                });
            }
        }
    }

    pub fn admins_at(&self, past: &Past) -> Vec<Id> {
        self.role_holders(Role::Admin, past)
    }

    pub fn mods_at(&self, past: &Past) -> Vec<Id> {
        self.role_holders(Role::Mod, past)
    }

    /// Did a removal in `past` that had seen `start` remove `identity`?
    /// `start` is the admit (or genesis) that made them a member.
    pub fn removed_after(&self, identity: &Id, start: &Id, past: &Past) -> bool {
        self.removals_in(past)
            .any(|(removal, removed)| removed.contains(identity) && self.is_before(start, removal))
    }

    /// Was `identity` revoked or did they leave, at any point in `past`?
    pub fn ever_removed(&self, identity: &Id, past: &Past) -> bool {
        self.removals_in(past)
            .any(|(_, removed)| removed.contains(identity))
    }

    fn removals_in<'a>(
        &'a self,
        past: &'a Past,
    ) -> impl Iterator<Item = (&'a Id, &'a Vec<Id>)> + 'a {
        self.removals
            .iter()
            .filter(|(id, _)| self.in_past(past, id))
    }

    /// Is this invite revoked in `past`, by `invite.revoke` or by removing
    /// its creator after the invite was made (SPEC §6.6)?
    pub fn invite_revoked(&self, invite: &Id, past: &Past) -> bool {
        let revoked_directly = self
            .pointing_in(*invite, past)
            .any(|(_, e)| matches!(e.facts, JournalFacts::InviteRevoke { .. }));
        let Some(creator) = self.accepted.get(invite).map(|e| e.author) else {
            return revoked_directly;
        };
        revoked_directly || self.removed_after(&creator, invite, past)
    }

    /// Is there a `mod.approve` of `target` in `past`?
    pub fn is_approved(&self, target: &Id, past: &Past) -> bool {
        self.pointing_in(*target, past)
            .any(|(_, e)| matches!(e.facts, JournalFacts::ModApprove { .. }))
    }

    /// Invite seats `author` has used in `past`: the sum of their invites' uses.
    pub fn seats_used(&self, author: &Id, past: &Past) -> u64 {
        self.of_type_in(INVITE_CREATE, past)
            .filter(|(id, _)| self.is_own(id))
            .map(|(_, e)| e)
            .filter(|e| e.author == *author)
            .filter_map(|e| match e.facts {
                JournalFacts::InviteCreate { uses, .. } => Some(u64::from(uses)),
                _ => None,
            })
            .sum()
    }

    /// How many admits in `past` used this invite.
    pub fn invite_uses(&self, invite: &Id, past: &Past) -> u64 {
        let count = self
            .pointing_in(*invite, past)
            .filter(|(id, _)| {
                self.admits
                    .get(id)
                    .is_some_and(|info| info.invite == Some(*invite))
            })
            .count();
        u64::try_from(count).unwrap_or(u64::MAX)
    }
}
