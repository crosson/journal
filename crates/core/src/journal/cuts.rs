//! Revocations cut (SPEC §9.4 Rule 1): an entry that needed a right, and
//! didn't see that right being taken away, is void.

use std::collections::{BTreeMap, BTreeSet};

use crate::id::Id;
use crate::journal::device::{Identities, signer_permission};
use crate::journal::entry_rules::check_entry;
use crate::journal::facts::JournalFacts;
use crate::journal::role_facts::Role;
use crate::journal::settle::Bans;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

/// What the accepted revocations and identity cuts void, and why.
#[derive(Debug, Default)]
pub struct FoundCuts {
    /// Each revocation's cuts, so a cut can be dropped if its revocation
    /// isn't in the final result (SPEC §9.4).
    pub by_revocation: BTreeMap<Id, BTreeSet<Id>>,
    /// Cuts from identity logs (device revokes and retires).
    pub by_identity: BTreeSet<Id>,
}

/// Find every cut, skipping banned ones. Genesis is never voided.
pub fn find_cuts(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    identities: &Identities,
    bans: &Bans,
) -> FoundCuts {
    let mut found = FoundCuts::default();
    let mut voided = BTreeSet::new();
    for revocation in revocation_order(state) {
        // A revocation voided by one ahead of it never takes effect.
        if voided.contains(&revocation) || bans.revocations.contains(&revocation) {
            continue;
        }
        let cut: BTreeSet<Id> = voided_by(state, entries, identities, &revocation)
            .into_iter()
            .filter(|id| *id != state.id && !bans.cuts.contains(&(revocation, *id)))
            .collect();
        if !cut.is_empty() {
            voided.extend(cut.iter().copied());
            found.by_revocation.insert(revocation, cut);
        }
    }
    found.by_identity = identity_cuts(state, entries, identities)
        .into_iter()
        .filter(|id| *id != state.id)
        .collect();
    found
}

pub(crate) fn is_revocation(facts: &JournalFacts) -> bool {
    matches!(
        facts,
        JournalFacts::MemberRevoke { .. }
            | JournalFacts::MemberLeave { .. }
            | JournalFacts::RoleRevoke { .. }
            | JournalFacts::ModLock { locked: true, .. }
            | JournalFacts::InviteRevoke { .. }
            | JournalFacts::Archive { .. }
    )
}

/// Revocations in causal order; of those ready at the same time, lower hash first.
fn revocation_order(state: &JournalState) -> Vec<Id> {
    let mut left: Vec<Id> = state
        .accepted
        .iter()
        .filter(|(id, e)| state.is_own(id) && is_revocation(&e.facts))
        .map(|(id, _)| *id)
        .collect();
    let mut order = Vec::with_capacity(left.len());
    while !left.is_empty() {
        // `left` is sorted, so the first ready one has the lowest hash.
        let ready = left
            .iter()
            .position(|r| !left.iter().any(|other| state.is_before(other, r)));
        let Some(at) = ready else {
            break;
        };
        order.push(left.remove(at));
    }
    order
}

/// Neither saw the other.
fn concurrent(state: &JournalState, a: &Id, b: &Id) -> bool {
    a != b && !state.is_before(a, b) && !state.is_before(b, a)
}

/// The entries one revocation voids: those it didn't see, that didn't see
/// it, and that needed what it took away.
pub(crate) fn voided_by(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    identities: &Identities,
    revocation: &Id,
) -> Vec<Id> {
    let Some(rev) = state.accepted.get(revocation) else {
        return Vec::new();
    };
    // Its line is the final heads, not its own past (SPEC §7.2).
    if let JournalFacts::Archive { final_heads, .. } = &rev.facts {
        return state.archive_cut(revocation, final_heads);
    }
    state
        .accepted
        .iter()
        .filter(|(id, _)| concurrent(state, id, revocation))
        .filter(|(id, entry)| match &rev.facts {
            JournalFacts::MemberRevoke { .. } => {
                let removed = state.removals.get(revocation);
                let theirs = removed.is_some_and(|r| r.contains(&entry.author));
                theirs || admitted_by_invite_of(state, &entry.facts, removed)
            }
            JournalFacts::MemberLeave { cut, .. } => {
                let leaver = entry.author == rev.author;
                let kept = entries.get(id).is_some_and(|e| {
                    cut.iter()
                        .any(|c| c.signer == e.envelope.signer && e.envelope.seq <= c.seq)
                });
                leaver && !kept
            }
            JournalFacts::RoleRevoke { target, role, .. } => {
                entry.author == *target
                    && needed_role(state, entries, identities, id, target, *role)
            }
            JournalFacts::ModLock { post, .. } => matches!(
                entry.facts,
                JournalFacts::CommentCreate { post: p } if p == *post
            ),
            JournalFacts::InviteRevoke { invite, .. } => matches!(
                &entry.facts,
                JournalFacts::MemberAdmit { invite: Some(proof) } if proof.invite == *invite
            ),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Revoking a member also revokes the invites they made (SPEC §6.6).
fn admitted_by_invite_of(
    state: &JournalState,
    facts: &JournalFacts,
    removed: Option<&Vec<Id>>,
) -> bool {
    let JournalFacts::MemberAdmit {
        invite: Some(proof),
    } = facts
    else {
        return false;
    };
    let inviter = state.accepted.get(&proof.invite).map(|e| e.author);
    match (inviter, removed) {
        (Some(inviter), Some(removed)) => removed.contains(&inviter),
        _ => false,
    }
}

/// Would this entry be refused if its author hadn't held `role`? Someone who
/// is both admin and mod loses only what the removed role gave.
fn needed_role(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    identities: &Identities,
    id: &Id,
    target: &Id,
    role: Role,
) -> bool {
    let (Some(accepted), Some(entry)) = (state.accepted.get(id), entries.get(id)) else {
        return false;
    };
    let mut settings = state.settings_at(&accepted.past);
    match role {
        Role::Admin => settings.admins.retain(|a| a != target),
        Role::Mod => settings.mods.retain(|m| m != target),
    }
    check_entry(
        state,
        &settings,
        &accepted.past,
        entry,
        &accepted.facts,
        identities,
    )
    .is_err()
}

/// Device revokes and retires from identity logs (SPEC §4.5): an entry must
/// be one of the cut's entries, or in one of their pasts, in this journal.
fn identity_cuts(
    state: &JournalState,
    entries: &BTreeMap<Id, &SignedEnvelope>,
    identities: &Identities,
) -> Vec<Id> {
    let mut voided = Vec::new();
    // Inherited entries had their identity cuts in the parent (SPEC §7.1).
    for (id, accepted) in state.accepted.iter().filter(|(id, _)| state.is_own(id)) {
        if let Some(entry) = entries.get(id)
            && identity_cut_applies(state, identities, entry, &accepted.facts)
        {
            voided.push(*id);
        }
    }
    voided
}

/// Is this accepted entry outside a device revoke or retire cut?
pub(crate) fn identity_cut_applies(
    state: &JournalState,
    identities: &Identities,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
) -> bool {
    let Ok(permission) = signer_permission(state, identities, entry, facts) else {
        return false;
    };
    let cuts = [permission.revoked_cut, permission.retired_cut];
    cuts.iter()
        .flatten()
        .any(|cut| !within_cut(state, &entry.id, cut))
}

fn within_cut(state: &JournalState, id: &Id, cut: &[Id]) -> bool {
    cut.iter().any(|c| {
        let past = match state.accepted.get(c) {
            Some(entry) => Some(&entry.past),
            None => state.links.get(c),
        };
        c == id || past.is_some_and(|p| state.in_past(p, id))
    })
}
