//! Who holds a role, and the rules for granting and removing roles (SPEC §6.1, §6.9).

use std::collections::BTreeSet;

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::role_facts::Role;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::limits::MAX_ADMINS;

impl JournalState {
    /// Holders of `role` as seen from `past`. For each person the latest grant
    /// or removal wins; leaving or being revoked after a grant cancels it.
    /// Genesis admins count as granted at genesis. Sorted.
    pub fn role_holders(&self, role: Role, past: &BTreeSet<Id>) -> Vec<Id> {
        let mut changes: Vec<(Id, Id, bool)> = Vec::new();
        if role == Role::Admin {
            for admin in &self.genesis_admins {
                changes.push((self.id, *admin, true));
            }
        }
        for id in past {
            let Some(entry) = self.accepted.get(id) else {
                continue;
            };
            match &entry.facts {
                JournalFacts::RoleGrant {
                    target, role: r, ..
                } if *r == role => {
                    changes.push((*id, *target, true));
                }
                JournalFacts::RoleRevoke {
                    target, role: r, ..
                } if *r == role => {
                    changes.push((*id, *target, false));
                }
                _ => {}
            }
        }
        let mut people: Vec<Id> = changes.iter().map(|(_, who, _)| *who).collect();
        people.sort();
        people.dedup();
        people
            .into_iter()
            .filter(|person| self.holds(person, &changes, past))
            .collect()
    }

    fn holds(&self, person: &Id, changes: &[(Id, Id, bool)], past: &BTreeSet<Id>) -> bool {
        let mine: Vec<(Id, (Id, bool))> = changes
            .iter()
            .filter(|(_, who, _)| who == person)
            .map(|(id, _, on)| (*id, (*id, *on)))
            .collect();
        match self.latest(&mine) {
            Some((grant, true)) => !self.removed_after(person, &grant, past),
            _ => false,
        }
    }

    /// Was this person ever granted a role after `start` (their admit)?
    pub fn granted_a_role_after(&self, person: &Id, start: &Id, past: &BTreeSet<Id>) -> bool {
        past.iter().any(|id| {
            let granted = matches!(
                self.accepted.get(id).map(|e| &e.facts),
                Some(JournalFacts::RoleGrant { target, .. }) if target == person
            );
            granted && self.is_before(start, id)
        })
    }
}

/// Admins grant roles, only to members. Admin grants also need a quorum,
/// checked by the caller, and admins stay at most 16.
pub fn check_role_grant(
    settings: &Settings,
    author: &Id,
    target: &Id,
    role: Role,
) -> Result<(), JournalError> {
    if !settings.is_admin(author) {
        return Err(JournalError::NotAdmin);
    }
    if !settings.is_member(target) {
        return Err(JournalError::TargetNotMember);
    }
    let new_admin = role == Role::Admin && !settings.is_admin(target);
    if new_admin && settings.admins.len() >= MAX_ADMINS {
        return Err(JournalError::TooManyAdmins);
    }
    Ok(())
}

/// Anyone may step down. Admins remove mods. Removing another admin also
/// needs a quorum, checked by the caller.
pub fn check_role_revoke(
    settings: &Settings,
    author: &Id,
    target: &Id,
    role: Role,
) -> Result<(), JournalError> {
    let holds = match role {
        Role::Admin => settings.is_admin(target),
        Role::Mod => settings.is_mod(target),
    };
    if !holds {
        return Err(JournalError::NoSuchRole);
    }
    if author == target {
        return Ok(());
    }
    match settings.is_admin(author) {
        true => Ok(()),
        false => Err(JournalError::NotAdmin),
    }
}
