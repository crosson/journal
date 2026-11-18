//! Facts for invites, admissions, and approvals (SPEC §6.6, §13.3).

use crate::cbor::Value;
use crate::error::JournalError;
use crate::fields::{get_bytes, get_id, get_public_key, id_value, optional_uint};
use crate::id::Id;
use crate::keys::{PublicKey, Signature};
use crate::registry::{invite_create_key, member_admit_key, mod_approve_key};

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
