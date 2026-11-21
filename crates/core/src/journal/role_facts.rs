//! Facts for role grants and removals, and the quorum parts (SPEC §6.9, §13.3).

use crate::cbor::Value;
use crate::error::JournalError;
use crate::fields::{field, get_bytes, get_id, get_public_key, get_text, id_value, optional_text};
use crate::id::Id;
use crate::journal::reason::ReasonCode;
use crate::keys::{PublicKey, Signature};
use crate::limits::MAX_ADMINS;
use crate::registry::{approval_key, role_grant_key, role_revoke_key};

pub const NONCE_LEN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    Mod,
}

/// One admin's yes, signed by one of their app devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Approval {
    pub admin: Id,
    pub signer: PublicKey,
    pub sig: Signature,
}

/// The parts every quorum action has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quorum {
    pub nonce: [u8; NONCE_LEN],
    pub approvals: Vec<Approval>,
}

impl Role {
    pub fn name(&self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Mod => "mod",
        }
    }

    pub fn from_name(name: &str) -> Result<Role, JournalError> {
        match name {
            "admin" => Ok(Role::Admin),
            "mod" => Ok(Role::Mod),
            _ => Err(JournalError::UnknownRole),
        }
    }
}

/// Target, role, and the quorum part (admins only).
pub fn read_role_grant(facts: &Value) -> Result<(Id, Role, Option<Quorum>), JournalError> {
    let target = get_id(facts, role_grant_key::TARGET)?;
    let role = Role::from_name(get_text(facts, role_grant_key::ROLE)?)?;
    let quorum = read_quorum(facts, role_grant_key::NONCE, role_grant_key::APPROVALS)?;
    require_quorum_for_admin(role, &quorum)?;
    Ok((target, role, quorum))
}

/// Target, role, reason, and quorum. Stepping down (target is the author)
/// needs no reason and no approvals.
pub fn read_role_revoke(
    facts: &Value,
    author: Option<Id>,
) -> Result<(Id, Role, Option<ReasonCode>, Option<Quorum>), JournalError> {
    let target = get_id(facts, role_revoke_key::TARGET)?;
    let role = Role::from_name(get_text(facts, role_revoke_key::ROLE)?)?;
    let reason = match optional_text(facts, role_revoke_key::REASON_CODE)? {
        Some(name) => Some(ReasonCode::from_name(name)?),
        None => None,
    };
    let quorum = read_quorum(facts, role_revoke_key::NONCE, role_revoke_key::APPROVALS)?;
    if author == Some(target) {
        if quorum.is_some() {
            return Err(JournalError::QuorumNotAllowed);
        }
        return Ok((target, role, reason, quorum));
    }
    if reason.is_none() {
        return Err(JournalError::ReasonRequired);
    }
    require_quorum_for_admin(role, &quorum)?;
    Ok((target, role, reason, quorum))
}

fn require_quorum_for_admin(role: Role, quorum: &Option<Quorum>) -> Result<(), JournalError> {
    match (role, quorum) {
        (Role::Admin, None) => Err(JournalError::QuorumNeeded),
        (Role::Mod, Some(_)) => Err(JournalError::QuorumNotAllowed),
        _ => Ok(()),
    }
}

/// Nonce and approvals come together or not at all.
pub(crate) fn read_quorum(
    facts: &Value,
    nonce_key: u64,
    approvals_key: u64,
) -> Result<Option<Quorum>, JournalError> {
    let has_nonce = facts.map_get(nonce_key).is_some();
    let has_approvals = facts.map_get(approvals_key).is_some();
    match (has_nonce, has_approvals) {
        (false, false) => return Ok(None),
        (true, true) => {}
        _ => return Err(JournalError::QuorumNeeded),
    }
    let nonce: [u8; NONCE_LEN] = get_bytes(facts, nonce_key)?
        .try_into()
        .map_err(|_| JournalError::BadNonce)?;
    let approvals = read_approvals(field(facts, approvals_key)?)?;
    Ok(Some(Quorum { nonce, approvals }))
}

/// A short list, one approval per admin.
fn read_approvals(value: &Value) -> Result<Vec<Approval>, JournalError> {
    let Value::Array(items) = value else {
        return Err(JournalError::BadApprovals);
    };
    if items.len() > MAX_ADMINS {
        return Err(JournalError::BadApprovals);
    }
    let mut approvals: Vec<Approval> = Vec::with_capacity(items.len());
    for item in items {
        if !matches!(item, Value::Map(_)) {
            return Err(JournalError::BadApprovals);
        }
        let approval = Approval {
            admin: get_id(item, approval_key::ADMIN)?,
            signer: get_public_key(item, approval_key::SIGNER)?,
            sig: Signature::from_bytes(get_bytes(item, approval_key::SIG)?)?,
        };
        if approvals.iter().any(|a| a.admin == approval.admin) {
            return Err(JournalError::BadApprovals);
        }
        approvals.push(approval);
    }
    Ok(approvals)
}

pub fn role_grant_value(target: &Id, role: Role, quorum: &Option<Quorum>) -> Value {
    let mut pairs = vec![
        (Value::Uint(role_grant_key::TARGET), id_value(target)),
        (Value::Uint(role_grant_key::ROLE), text(role.name())),
    ];
    push_quorum(
        &mut pairs,
        role_grant_key::NONCE,
        role_grant_key::APPROVALS,
        quorum,
    );
    Value::Map(pairs)
}

pub fn role_revoke_value(
    target: &Id,
    role: Role,
    reason: &Option<ReasonCode>,
    quorum: &Option<Quorum>,
) -> Value {
    let mut pairs = vec![
        (Value::Uint(role_revoke_key::TARGET), id_value(target)),
        (Value::Uint(role_revoke_key::ROLE), text(role.name())),
    ];
    if let Some(reason) = reason {
        pairs.push((
            Value::Uint(role_revoke_key::REASON_CODE),
            text(reason.name()),
        ));
    }
    push_quorum(
        &mut pairs,
        role_revoke_key::NONCE,
        role_revoke_key::APPROVALS,
        quorum,
    );
    Value::Map(pairs)
}

pub(crate) fn push_quorum(
    pairs: &mut Vec<(Value, Value)>,
    nonce_key: u64,
    approvals_key: u64,
    quorum: &Option<Quorum>,
) {
    let Some(quorum) = quorum else {
        return;
    };
    let approvals = quorum
        .approvals
        .iter()
        .map(|a| {
            Value::Map(vec![
                (Value::Uint(approval_key::ADMIN), id_value(&a.admin)),
                (
                    Value::Uint(approval_key::SIGNER),
                    Value::Bytes(a.signer.as_bytes().to_vec()),
                ),
                (
                    Value::Uint(approval_key::SIG),
                    Value::Bytes(a.sig.as_bytes().to_vec()),
                ),
            ])
        })
        .collect();
    pairs.push((Value::Uint(nonce_key), Value::Bytes(quorum.nonce.to_vec())));
    pairs.push((Value::Uint(approvals_key), Value::Array(approvals)));
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
