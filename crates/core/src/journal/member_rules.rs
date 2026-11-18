//! Rules for invites, admits, and approvals that need the journal's past (SPEC §6.6).

use std::collections::BTreeSet;

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::facts::JournalFacts;
use crate::journal::knobs::Admission;
use crate::journal::member_facts::InviteProof;
use crate::journal::members::AdmitInfo;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;

/// A member may invite while they have seats left. Admins have no limit.
pub fn check_invite_create(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    uses: u16,
) -> Result<(), JournalError> {
    if !settings.is_member(author) {
        return Err(JournalError::NotMember);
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
    past: &BTreeSet<Id>,
    author: &Id,
    proof: &Option<InviteProof>,
) -> Result<(), JournalError> {
    if settings.is_member(author) {
        return Err(JournalError::AlreadyMember);
    }
    let Some(proof) = proof else {
        return match settings.knobs.admission {
            Admission::Invite => Err(JournalError::NotJoinable),
            Admission::Approval | Admission::Open => Ok(()),
        };
    };
    let invite = state
        .accepted
        .get(&proof.invite)
        .filter(|_| past.contains(&proof.invite));
    let Some(JournalFacts::InviteCreate { invite_pub, uses }) = invite.map(|e| &e.facts) else {
        return Err(JournalError::UnknownInvite);
    };
    invite_pub
        .verify_invite(&state.id, author, &proof.sig)
        .map_err(|_| JournalError::BadInviteSig)?;
    if state.invite_uses(&proof.invite, past) >= u64::from(*uses) {
        return Err(JournalError::InviteUsedUp);
    }
    Ok(())
}

/// Admins approve for now; mods join them in Step 3.5. A target is a join
/// request in this entry's past, or a member. Posts come in Step 3.3.
pub fn check_approve(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    author: &Id,
    target: &Id,
) -> Result<(), JournalError> {
    if !settings.is_admin(author) {
        return Err(JournalError::NotAdmin);
    }
    let is_request = past.contains(target)
        && state
            .admits
            .get(target)
            .is_some_and(|info| info.needs_approval);
    if is_request || settings.is_member(target) {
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
