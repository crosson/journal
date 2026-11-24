//! Facts for invites, admissions, and approvals (SPEC §6.6, §13.3).

use crate::cbor::Value;
use crate::error::{EntryError, JournalError};
use crate::fields::{
    field, get_bytes, get_id, get_public_key, get_text, get_u64, id_value, optional_bool,
    optional_text, optional_uint,
};
use crate::id::Id;
use crate::journal::reason::{ReasonCode, Sweep};
use crate::keys::{PublicKey, Signature};
use crate::registry::{
    invite_create_key, invite_revoke_key, leave_cut_key, member_admit_key, member_leave_key,
    member_revoke_key, mod_approve_key,
};

/// The proof in an admit: which invite, and the invite key's signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InviteProof {
    pub invite: Id,
    pub sig: Signature,
}

pub fn read_uses(facts: &Value) -> Result<u16, JournalError> {
    match optional_uint(facts, invite_create_key::USES)? {
        Some(n) if n >= 1 && n <= u64::from(u16::MAX) => {
            u16::try_from(n).map_err(|_| JournalError::BadUses)
        }
        _ => Err(JournalError::BadUses),
    }
}

pub fn read_invite_pub(facts: &Value) -> Result<PublicKey, JournalError> {
    Ok(get_public_key(facts, invite_create_key::INVITE_PUB)?)
}

/// Both halves or neither: an invite with no signature proves nothing.
pub fn read_invite_proof(facts: &Value) -> Result<Option<InviteProof>, JournalError> {
    let has_invite = facts.map_get(member_admit_key::INVITE).is_some();
    let has_sig = facts.map_get(member_admit_key::INVITE_SIG).is_some();
    match (has_invite, has_sig) {
        (false, false) => Ok(None),
        (true, true) => Ok(Some(InviteProof {
            invite: get_id(facts, member_admit_key::INVITE)?,
            sig: Signature::from_bytes(get_bytes(facts, member_admit_key::INVITE_SIG)?)?,
        })),
        _ => Err(JournalError::InviteHalfMissing),
    }
}

pub fn read_approve_target(facts: &Value) -> Result<Id, JournalError> {
    Ok(get_id(facts, mod_approve_key::TARGET)?)
}

pub fn invite_create_value(invite_pub: &PublicKey, uses: u16) -> Value {
    Value::Map(vec![
        (
            Value::Uint(invite_create_key::INVITE_PUB),
            Value::Bytes(invite_pub.as_bytes().to_vec()),
        ),
        (
            Value::Uint(invite_create_key::USES),
            Value::Uint(u64::from(uses)),
        ),
    ])
}

pub fn member_admit_value(proof: &Option<InviteProof>) -> Value {
    let Some(proof) = proof else {
        return Value::Map(Vec::new());
    };
    Value::Map(vec![
        (
            Value::Uint(member_admit_key::INVITE),
            id_value(&proof.invite),
        ),
        (
            Value::Uint(member_admit_key::INVITE_SIG),
            Value::Bytes(proof.sig.as_bytes().to_vec()),
        ),
    ])
}

pub fn approve_value(target: &Id) -> Value {
    Value::Map(vec![(
        Value::Uint(mod_approve_key::TARGET),
        id_value(target),
    )])
}

/// One device's place in a `member.leave` cut: its entries up to `seq` count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaveCut {
    pub signer: PublicKey,
    pub seq: u64,
}

pub fn read_invite_revoke(facts: &Value) -> Result<(Id, Option<ReasonCode>), JournalError> {
    let invite = get_id(facts, invite_revoke_key::INVITE)?;
    let reason = match optional_text(facts, invite_revoke_key::REASON_CODE)? {
        Some(name) => Some(ReasonCode::from_name(name)?),
        None => None,
    };
    Ok((invite, reason))
}

/// Target, reason, sweep (none if left out), and branch (false if left out).
pub fn read_member_revoke(facts: &Value) -> Result<(Id, ReasonCode, Sweep, bool), JournalError> {
    let target = get_id(facts, member_revoke_key::TARGET)?;
    let reason = ReasonCode::from_name(get_text(facts, member_revoke_key::REASON_CODE)?)?;
    let sweep = match optional_text(facts, member_revoke_key::SWEEP)? {
        Some(name) => Sweep::from_name(name)?,
        None => Sweep::None,
    };
    let branch = optional_bool(facts, member_revoke_key::BRANCH)?.unwrap_or(false);
    Ok((target, reason, sweep, branch))
}

pub fn read_member_leave(facts: &Value) -> Result<(bool, Vec<LeaveCut>), JournalError> {
    let delete_content = optional_bool(facts, member_leave_key::DELETE_CONTENT)?
        .ok_or(EntryError::MissingField(member_leave_key::DELETE_CONTENT))?;
    let Value::Array(items) = field(facts, member_leave_key::CUT)? else {
        return Err(JournalError::BadCut);
    };
    let mut cut = Vec::with_capacity(items.len());
    for item in items {
        if !matches!(item, Value::Map(_)) {
            return Err(JournalError::BadCut);
        }
        let place = LeaveCut {
            signer: get_public_key(item, leave_cut_key::SIGNER)?,
            seq: get_u64(item, leave_cut_key::SEQ)?,
        };
        if cut.iter().any(|c: &LeaveCut| c.signer == place.signer) {
            return Err(JournalError::BadCut);
        }
        cut.push(place);
    }
    Ok((delete_content, cut))
}

pub fn invite_revoke_value(invite: &Id, reason: &Option<ReasonCode>) -> Value {
    let mut pairs = vec![(Value::Uint(invite_revoke_key::INVITE), id_value(invite))];
    if let Some(reason) = reason {
        pairs.push((
            Value::Uint(invite_revoke_key::REASON_CODE),
            text(reason.name()),
        ));
    }
    Value::Map(pairs)
}

pub fn member_revoke_value(target: &Id, reason: ReasonCode, sweep: Sweep, branch: bool) -> Value {
    Value::Map(vec![
        (Value::Uint(member_revoke_key::TARGET), id_value(target)),
        (
            Value::Uint(member_revoke_key::REASON_CODE),
            text(reason.name()),
        ),
        (Value::Uint(member_revoke_key::SWEEP), text(sweep.name())),
        (Value::Uint(member_revoke_key::BRANCH), Value::Bool(branch)),
    ])
}

pub fn member_leave_value(delete_content: bool, cut: &[LeaveCut]) -> Value {
    let items = cut
        .iter()
        .map(|c| {
            Value::Map(vec![
                (
                    Value::Uint(leave_cut_key::SIGNER),
                    Value::Bytes(c.signer.as_bytes().to_vec()),
                ),
                (Value::Uint(leave_cut_key::SEQ), Value::Uint(c.seq)),
            ])
        })
        .collect();
    Value::Map(vec![
        (
            Value::Uint(member_leave_key::DELETE_CONTENT),
            Value::Bool(delete_content),
        ),
        (Value::Uint(member_leave_key::CUT), Value::Array(items)),
    ])
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
