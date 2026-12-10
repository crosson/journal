//! The rules an entry must pass, given the journal as it saw it (SPEC §9.2 step 3).

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::archive::check_archive;
use crate::journal::content_rules::{
    check_comment, check_delete, check_edit, check_post, check_star,
};
use crate::journal::device::Identities;
use crate::journal::facts::JournalFacts;
use crate::journal::hide_prune::{check_hide, check_prune};
use crate::journal::knobs::{Admission, KnobChanges, Visibility};
use crate::journal::member_rules::{
    check_admit, check_approve, check_invite_create, check_invite_revoke, check_leave,
    check_member_revoke,
};
use crate::journal::mod_rules::{check_move, check_post_action};
use crate::journal::past::Past;
use crate::journal::proposals::{
    check_approve as check_quorum_approve, check_cancel, check_propose,
};
use crate::journal::quorum::check_quorum;
use crate::journal::roles::{check_role_grant, check_role_revoke};
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

/// Rules that need the journal as this entry saw it.
pub fn check_entry(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
    identities: &Identities,
) -> Result<(), JournalError> {
    let author = entry.envelope.author.ok_or(JournalError::NotAdmin)?;
    let body_len = entry.envelope.body_len;
    // Its author knew the journal was frozen (SPEC §7.2).
    if state.archived_in(past) {
        return Err(JournalError::JournalArchived);
    }
    // A successor starts from its snapshot; everything comes after it (§7.3).
    if let Some(snapshot) = &state.snapshot
        && !state.in_past(past, &snapshot.end)
    {
        return Err(JournalError::SnapshotNotSeen);
    }
    match facts {
        JournalFacts::Genesis { .. } => Err(JournalError::GenesisNotFirst),
        JournalFacts::Knobs(changes) => {
            require_admin(settings, &author)?;
            check_knob_changes(settings, changes)
        }
        JournalFacts::TopicCreate { .. } => require_admin(settings, &author),
        JournalFacts::TopicUpdate { topic, .. } => {
            require_admin(settings, &author)?;
            match settings.topic(topic) {
                Some(_) => Ok(()),
                None => Err(JournalError::UnknownTopic),
            }
        }
        JournalFacts::InviteCreate { uses, .. } => {
            check_invite_create(state, settings, past, &author, *uses)
        }
        JournalFacts::MemberAdmit { invite } => check_admit(state, settings, past, &author, invite),
        JournalFacts::ModApprove { target } => {
            check_approve(state, settings, past, &author, target)
        }
        JournalFacts::InviteRevoke { invite, reason } => {
            check_invite_revoke(state, settings, past, &author, invite, reason)
        }
        JournalFacts::MemberRevoke { target, sweep, .. } => {
            check_member_revoke(settings, &author, target, *sweep)
        }
        JournalFacts::MemberLeave { .. } => check_leave(settings, &author),
        JournalFacts::PostCreate { topic } => check_post(settings, &author, topic, body_len),
        JournalFacts::CommentCreate { post } => {
            check_comment(state, settings, past, &author, post, body_len)
        }
        JournalFacts::ContentEdit { target } => {
            check_edit(state, settings, past, &author, target, body_len)
        }
        JournalFacts::StarSet { post, .. } => check_star(state, settings, past, &author, post),
        JournalFacts::ContentDelete { target } => {
            check_delete(state, settings, past, &author, target)
        }
        JournalFacts::ModPin { post, .. } | JournalFacts::ModLock { post, .. } => {
            check_post_action(state, settings, past, &author, post)
        }
        JournalFacts::ModMove { post, to_topic, .. } => {
            check_move(state, settings, past, &author, post, to_topic)
        }
        JournalFacts::ModHide { target, .. } => check_hide(state, settings, past, &author, target),
        JournalFacts::ModPrune { target, .. } => {
            check_prune(state, settings, past, &author, target)
        }
        JournalFacts::RoleGrant { target, role, .. } => {
            check_role_grant(settings, &author, target, *role)?;
            check_any_quorum(state, settings, identities, past, entry, facts)
        }
        JournalFacts::RoleRevoke { target, role, .. } => {
            check_role_revoke(settings, &author, target, *role)?;
            check_any_quorum(state, settings, identities, past, entry, facts)
        }
        // Snapshot parts are placed with the genesis; one anywhere else is out of place.
        JournalFacts::Snapshot(_) => Err(JournalError::SnapshotOutOfPlace),
        JournalFacts::Archive { final_heads, .. } => {
            check_archive(state, past, final_heads)?;
            check_any_quorum(state, settings, identities, past, entry, facts)
        }
        JournalFacts::QuorumPropose {
            action,
            facts,
            approval,
        } => check_propose(state, settings, entry, action, facts, approval),
        JournalFacts::QuorumApprove { proposal, approval } => {
            check_quorum_approve(state, settings, past, entry, proposal, approval)
        }
        JournalFacts::QuorumCancel { proposal } => check_cancel(state, past, entry, proposal),
    }
}

/// Run the quorum check when the entry carries one (admin changes do).
fn check_any_quorum(
    state: &JournalState,
    settings: &Settings,
    identities: &Identities,
    past: &Past,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
) -> Result<(), JournalError> {
    let quorum = match facts {
        JournalFacts::RoleGrant { quorum, .. } | JournalFacts::RoleRevoke { quorum, .. } => {
            quorum.as_ref()
        }
        JournalFacts::Archive { quorum, .. } => Some(quorum),
        _ => None,
    };
    match quorum {
        Some(quorum) => check_quorum(state, settings, identities, past, entry, quorum),
        None => Ok(()),
    }
}

fn require_admin(settings: &Settings, author: &Id) -> Result<(), JournalError> {
    match settings.is_admin(author) {
        true => Ok(()),
        false => Err(JournalError::NotAdmin),
    }
}

fn check_knob_changes(settings: &Settings, changes: &KnobChanges) -> Result<(), JournalError> {
    if let Some(level) = changes.protocol
        && u32::from(level) != u32::from(settings.knobs.protocol) + 1
    {
        return Err(JournalError::ProtocolNotNext);
    }
    let protocol = changes.protocol.unwrap_or(settings.knobs.protocol);
    if changes.images.is_some() && protocol < 2 {
        return Err(JournalError::ImagesNeedProtocol);
    }
    let private = settings.knobs.visibility == Visibility::Private;
    if private && changes.admission == Some(Admission::Open) {
        return Err(JournalError::OpenWhilePrivate);
    }
    Ok(())
}
