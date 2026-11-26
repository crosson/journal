//! Admin proposals inside the journal (SPEC §6.9). They carry approvals
//! for a quorum action until an admin publishes it, and change nothing
//! themselves. A cancel sticks: the action can't be done after it.

use crate::cbor::Value;
use crate::error::JournalError;
use crate::fields::{field, get_bytes, get_id, get_public_key, get_text, id_value};
use crate::id::Id;
use crate::journal::archive::read_archive;
use crate::journal::facts::JournalFacts;
use crate::journal::past::Past;
use crate::journal::quorum::quorum_digest;
use crate::journal::role_facts::{Quorum, Role, read_role_grant, read_role_revoke};
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::keys::{PublicKey, Signature};
use crate::registry::{
    JOURNAL_ARCHIVE, QUORUM_CANCEL, ROLE_GRANT, ROLE_REVOKE, approval_key, quorum_approve_key,
    quorum_cancel_key, quorum_propose_key,
};
use crate::signed::SignedEnvelope;

/// The author's own approval, signed by the entry's own signer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnApproval {
    pub signer: PublicKey,
    pub sig: Signature,
}

/// `action`, its facts (with no approvals), and the proposer's approval.
pub fn read_propose(facts: &Value) -> Result<JournalFacts, JournalError> {
    let action = get_text(facts, quorum_propose_key::ACTION)?.to_string();
    let inner = field(facts, quorum_propose_key::FACTS)?.clone();
    check_action(&action, &inner)?;
    Ok(JournalFacts::QuorumPropose {
        action,
        facts: inner,
        approval: read_own(field(facts, quorum_propose_key::APPROVAL)?)?,
    })
}

pub fn read_approve(facts: &Value) -> Result<JournalFacts, JournalError> {
    Ok(JournalFacts::QuorumApprove {
        proposal: get_id(facts, quorum_approve_key::PROPOSAL)?,
        approval: read_own(field(facts, quorum_approve_key::APPROVAL)?)?,
    })
}

pub fn read_cancel(facts: &Value) -> Result<JournalFacts, JournalError> {
    Ok(JournalFacts::QuorumCancel {
        proposal: get_id(facts, quorum_cancel_key::PROPOSAL)?,
    })
}

/// The action a proposal holds, as facts with no approvals yet.
pub fn proposed_facts(action: &str, facts: &Value) -> Result<JournalFacts, JournalError> {
    check_action(action, facts)?;
    match action {
        ROLE_GRANT => {
            let (target, role, quorum) = read_role_grant(facts)?;
            Ok(JournalFacts::RoleGrant {
                target,
                role,
                quorum,
            })
        }
        ROLE_REVOKE => {
            let (target, role, reason, quorum) = read_role_revoke(facts, None)?;
            Ok(JournalFacts::RoleRevoke {
                target,
                role,
                reason,
                quorum,
            })
        }
        _ => read_archive(facts),
    }
}

/// The facts must read as an admin change or an archive, with a nonce and
/// no approvals yet.
fn check_action(action: &str, facts: &Value) -> Result<(), JournalError> {
    let quorum: Option<Quorum> = match action {
        ROLE_GRANT => match read_role_grant(facts)? {
            (_, Role::Admin, quorum) => quorum,
            _ => None,
        },
        // No author: a proposal is never a step down.
        ROLE_REVOKE => match read_role_revoke(facts, None)? {
            (_, Role::Admin, _, quorum) => quorum,
            _ => None,
        },
        JOURNAL_ARCHIVE => match read_archive(facts)? {
            JournalFacts::Archive { quorum, .. } => Some(quorum),
            _ => None,
        },
        _ => return Err(JournalError::NotAQuorumAction),
    };
    match quorum {
        Some(quorum) if quorum.approvals.is_empty() => Ok(()),
        _ => Err(JournalError::NotAQuorumAction),
    }
}

fn read_own(value: &Value) -> Result<OwnApproval, JournalError> {
    Ok(OwnApproval {
        signer: get_public_key(value, approval_key::SIGNER)?,
        sig: Signature::from_bytes(get_bytes(value, approval_key::SIG)?)?,
    })
}

fn own_value(approval: &OwnApproval) -> Value {
    Value::Map(vec![
        (
            Value::Uint(approval_key::SIGNER),
            Value::Bytes(approval.signer.as_bytes().to_vec()),
        ),
        (
            Value::Uint(approval_key::SIG),
            Value::Bytes(approval.sig.as_bytes().to_vec()),
        ),
    ])
}

pub fn propose_value(action: &str, facts: &Value, approval: &OwnApproval) -> Value {
    Value::Map(vec![
        (
            Value::Uint(quorum_propose_key::ACTION),
            Value::Text(action.to_string()),
        ),
        (Value::Uint(quorum_propose_key::FACTS), facts.clone()),
        (
            Value::Uint(quorum_propose_key::APPROVAL),
            own_value(approval),
        ),
    ])
}

pub fn approve_value(proposal: &Id, approval: &OwnApproval) -> Value {
    Value::Map(vec![
        (
            Value::Uint(quorum_approve_key::PROPOSAL),
            id_value(proposal),
        ),
        (
            Value::Uint(quorum_approve_key::APPROVAL),
            own_value(approval),
        ),
    ])
}

pub fn cancel_value(proposal: &Id) -> Value {
    Value::Map(vec![(
        Value::Uint(quorum_cancel_key::PROPOSAL),
        id_value(proposal),
    )])
}

/// An admin proposes, approving it themself.
pub fn check_propose(
    state: &JournalState,
    settings: &Settings,
    entry: &SignedEnvelope,
    action: &str,
    facts: &Value,
    approval: &OwnApproval,
) -> Result<(), JournalError> {
    require_admin(settings, entry)?;
    let digest = quorum_digest(action, facts).ok_or(JournalError::NotAQuorumAction)?;
    check_own(state, entry, action, &digest, approval)
}

/// Another admin agrees with a proposal they have seen, not cancelled.
pub fn check_approve(
    state: &JournalState,
    settings: &Settings,
    past: &Past,
    entry: &SignedEnvelope,
    proposal: &Id,
    approval: &OwnApproval,
) -> Result<(), JournalError> {
    require_admin(settings, entry)?;
    let (action, digest) = proposal_in(state, past, proposal)?;
    if is_cancelled(state, past, &digest) {
        return Err(JournalError::ProposalCancelled);
    }
    check_own(state, entry, &action, &digest, approval)
}

/// Only the proposer withdraws a proposal.
pub fn check_cancel(
    state: &JournalState,
    past: &Past,
    entry: &SignedEnvelope,
    proposal: &Id,
) -> Result<(), JournalError> {
    proposal_in(state, past, proposal)?;
    let proposer = state.accepted.get(proposal).map(|a| a.author);
    match proposer == entry.envelope.author {
        true => Ok(()),
        false => Err(JournalError::NotProposer),
    }
}

/// Is a proposal for this exact action cancelled in this past?
pub fn is_cancelled(state: &JournalState, past: &Past, digest: &Id) -> bool {
    state.of_type_in(QUORUM_CANCEL, past).any(|(_, cancel)| {
        let JournalFacts::QuorumCancel { proposal } = &cancel.facts else {
            return false;
        };
        state
            .accepted
            .get(proposal)
            .and_then(|p| proposal_digest(&p.facts))
            .is_some_and(|(_, d)| d == *digest)
    })
}

/// A proposal's action and the hash its approvals sign.
pub fn proposal_digest(facts: &JournalFacts) -> Option<(String, Id)> {
    let JournalFacts::QuorumPropose { action, facts, .. } = facts else {
        return None;
    };
    Some((action.clone(), quorum_digest(action, facts)?))
}

fn proposal_in(state: &JournalState, past: &Past, id: &Id) -> Result<(String, Id), JournalError> {
    if !state.in_past(past, id) {
        return Err(JournalError::NotAProposal);
    }
    state
        .accepted
        .get(id)
        .and_then(|a| proposal_digest(&a.facts))
        .ok_or(JournalError::NotAProposal)
}

/// The approval is by the entry's own signer, and signs this action here.
fn check_own(
    state: &JournalState,
    entry: &SignedEnvelope,
    action: &str,
    digest: &Id,
    approval: &OwnApproval,
) -> Result<(), JournalError> {
    if approval.signer != entry.envelope.signer {
        return Err(JournalError::BadOwnApproval);
    }
    approval
        .signer
        .verify_approval(&state.id, action, digest, &approval.sig)
        .map_err(|_| JournalError::BadOwnApproval)
}

fn require_admin(settings: &Settings, entry: &SignedEnvelope) -> Result<(), JournalError> {
    match entry.envelope.author.is_some_and(|a| settings.is_admin(&a)) {
        true => Ok(()),
        false => Err(JournalError::NotAdmin),
    }
}
