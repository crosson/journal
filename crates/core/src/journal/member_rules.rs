//! Rules for invites, admits, and approvals that need the journal's past (SPEC §6.6).

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::knobs::Admission;
use crate::journal::member_facts::InviteProof;
use crate::journal::members::AdmitInfo;
use crate::journal::past::Past;
use crate::journal::reason::{ReasonCode, Sweep};
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;

/// A graduated member may invite while they have seats left. Admins have no limit.
pub fn check_invite_create(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    uses: u16,
) -> Result<(), JournalError> {
    let Some(member) = settings.member(author) else {
        return Err(JournalError::NotMember);
    };
    if !member.graduated {
        return Err(JournalError::OnProbation);
    }
    if settings.is_admin(author) {
        return Ok(());
    }
    let wanted = state.seats_used(author, past) + u64::from(uses);
    if wanted > u64::from(settings.knobs.invite_quota) {
        return Err(JournalError::OverQuota);
    }
    Ok(())
}

/// Join with an invite (any mode), or ask to join (approval or open mode).
pub fn check_admit(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    proof: &Option<InviteProof>,
) -> Result<(), JournalError> {
    if settings.is_member(author) {
        return Err(JournalError::AlreadyMember);
    }
    let Some(proof) = proof else {
        if state.ever_removed(author, past) {
            return Err(JournalError::RejoinNeedsInvite);
        }
        return match settings.knobs.admission {
            Admission::Invite => Err(JournalError::NotJoinable),
            Admission::Approval | Admission::Open => Ok(()),
        };
    };
    let invite = state
        .accepted
        .get(&proof.invite)
        .filter(|_| state.in_past(past, &proof.invite));
    let Some(JournalFacts::InviteCreate { invite_pub, uses }) = invite.map(|e| &e.facts) else {
        return Err(JournalError::UnknownInvite);
    };
    if !state.is_own(&proof.invite) {
        return Err(JournalError::InheritedInvite);
    }
    invite_pub
        .verify_invite(&state.id, author, &proof.sig)
        .map_err(|_| JournalError::BadInviteSig)?;
    if state.invite_revoked(&proof.invite, past) {
        return Err(JournalError::InviteRevoked);
    }
    if state.invite_uses(&proof.invite, past) >= u64::from(*uses) {
        return Err(JournalError::InviteUsedUp);
    }
    Ok(())
}

/// Mods approve. A target is a join request or a post or comment in this
/// entry's past, or a member.
pub fn check_approve(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    if !settings.can_moderate(author) {
        return Err(JournalError::NotMod);
    }
    let is_request = state.in_past(past, target)
        && state
            .admits
            .get(target)
            .is_some_and(|info| info.needs_approval);
    let is_content = matches!(
        state.content_in(target, past),
        Some((
            JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. },
            _
        ))
    );
    if is_request || is_content || settings.is_member(target) {
        return Ok(());
    }
    Err(JournalError::UnknownTarget)
}

/// What to remember about an accepted admit.
pub fn admit_info(settings: &Settings, author: Id, proof: &Option<InviteProof>) -> AdmitInfo {
    AdmitInfo {
        identity: author,
        invite: proof.map(|p| p.invite),
        needs_approval: proof.is_none() && settings.knobs.admission == Admission::Approval,
        bar: settings.knobs.probation_posts,
    }
}

/// The inviter may take back their own invite. Anyone else needs to be a
/// mod and give a reason (SPEC §13.3).
pub fn check_invite_revoke(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    author: &Id,
    invite: &Id,
    reason: &Option<ReasonCode>,
) -> Result<(), JournalError> {
    if !settings.is_member(author) {
        return Err(JournalError::NotMember);
    }
    let creator = match state.accepted.get(invite).map(|e| (&e.facts, e.author)) {
        Some((JournalFacts::InviteCreate { .. }, creator)) if state.in_past(past, invite) => {
            creator
        }
        _ => return Err(JournalError::UnknownInvite),
    };
    if creator == *author {
        return Ok(());
    }
    if !settings.can_moderate(author) {
        return Err(JournalError::NotMod);
    }
    if reason.is_none() {
        return Err(JournalError::ReasonRequired);
    }
    Ok(())
}

/// Mods revoke, never someone with a role. A sweep that prunes needs an
/// admin (SPEC §6.2).
pub fn check_member_revoke(
    settings: &Settings,
    author: &Id,
    target: &Id,
    sweep: Sweep,
) -> Result<(), JournalError> {
    if !settings.can_moderate(author) {
        return Err(JournalError::NotMod);
    }
    if sweep == Sweep::Prune && !settings.is_admin(author) {
        return Err(JournalError::NotAdmin);
    }
    if !settings.is_member(target) {
        return Err(JournalError::TargetNotMember);
    }
    if settings.holds_role(target) {
        return Err(JournalError::HoldsRole);
    }
    Ok(())
}

pub fn check_leave(settings: &Settings, author: &Id) -> Result<(), JournalError> {
    match settings.is_member(author) {
        true => Ok(()),
        false => Err(JournalError::NotMember),
    }
}

/// The target, plus (for a branch revoke) everyone admitted through their
/// invites, all the way down. Role holders and everyone below them are skipped.
pub fn revoked_people(
    state: &JournalState,
    settings: &Settings,
    target: Id,
    branch: bool,
) -> Vec<Id> {
    let mut removed = vec![target];
    if !branch {
        return removed;
    }
    loop {
        let mut grew = false;
        for member in &settings.members {
            if removed.contains(&member.identity) || settings.holds_role(&member.identity) {
                continue;
            }
            let inviter = member
                .invite
                .and_then(|invite| state.accepted.get(&invite))
                .map(|e| e.author)
                .or(member.invited_by);
            if inviter.is_some_and(|inviter| removed.contains(&inviter)) {
                removed.push(member.identity);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    removed.sort();
    removed
}

#[cfg(test)]
mod tests {
    // Test helpers may panic; that is how a test fails.
    #![allow(clippy::unwrap_used)]

    use std::collections::{BTreeMap, BTreeSet};

    use super::revoked_people;
    use crate::id::Id;
    use crate::journal::facts::JournalFacts;
    use crate::journal::knobs::{Admission, Knobs, Visibility};
    use crate::journal::members::Member;
    use crate::journal::past::Past;
    use crate::journal::settings::Settings;
    use crate::journal::state::{Accepted, JournalState};
    use crate::keys::SecretKey;

    fn id(name: &str) -> Id {
        Id::hash_of(name.as_bytes())
    }

    fn knobs() -> Knobs {
        Knobs {
            protocol: 1,
            visibility: Visibility::Public,
            admission: Admission::Invite,
            invite_quota: 5,
            probation_posts: 3,
            probation_approval: true,
            post_max_bytes: 1024,
            archive_warn_bytes: 1,
            images: crate::journal::Images::Off,
        }
    }

    /// An accepted invite made by `inviter`.
    fn invite(inviter: &str) -> Accepted {
        Accepted {
            author: id(inviter),
            facts: JournalFacts::InviteCreate {
                invite_pub: SecretKey::from_bytes(&[1; 32]).public_key(),
                uses: 1,
            },
            past: Past::default(),
        }
    }

    fn member(name: &str, invited_by: Option<&str>) -> Member {
        Member {
            identity: id(name),
            admit: None,
            invite: invited_by.map(|inviter| id(&format!("invite from {inviter}"))),
            invited_by: None,
            bar: 0,
            graduated: true,
        }
    }

    /// Joe invited Sam (now an admin) and Kim. Sam invited Pat.
    #[test]
    fn branch_revoke_skips_role_holders_and_their_branch() {
        let mut accepted = BTreeMap::new();
        for inviter in ["joe", "sam"] {
            accepted.insert(id(&format!("invite from {inviter}")), invite(inviter));
        }
        let state = JournalState {
            id: id("journal"),
            founder: id("founder"),
            genesis_admins: vec![id("founder")],
            genesis_knobs: knobs(),
            roots: Vec::new(),
            inherited: BTreeSet::new(),
            snapshot: None,
            accepted,
            admits: BTreeMap::new(),
            removals: BTreeMap::new(),
            quorum_digests: BTreeMap::new(),
            posts_without_approval: BTreeSet::new(),
            held_when_made: BTreeSet::new(),
            rejected: Vec::new(),
            not_placed: Vec::new(),
            missing_bodies: Vec::new(),
            bad_bodies: Vec::new(),
            links: BTreeMap::new(),
            signed: BTreeMap::new(),
            forks: Vec::new(),
            pointing_at: BTreeMap::new(),
            by_type: BTreeMap::new(),
            posts_by_author: BTreeMap::new(),
            settings_after: BTreeMap::new(),
            lanes: BTreeMap::new(),
            lane_ends: Vec::new(),
            needs_newer: false,
        };
        let settings = Settings {
            knobs: knobs(),
            admins: vec![id("founder"), id("sam")],
            topics: Vec::new(),
            mods: Vec::new(),
            members: vec![
                member("founder", None),
                member("joe", None),
                member("sam", Some("joe")),
                member("kim", Some("joe")),
                member("pat", Some("sam")),
            ],
        };
        let mut want = vec![id("joe"), id("kim")];
        want.sort();
        assert_eq!(revoked_people(&state, &settings, id("joe"), true), want);
        assert_eq!(
            revoked_people(&state, &settings, id("joe"), false),
            vec![id("joe")]
        );
    }
}
