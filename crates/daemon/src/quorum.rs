//! Admin quorum actions, passed between admins by copy and paste (SPEC
//! §6.9). A proposal block holds only what to do; each side rebuilds the
//! exact entry from it, so an admin approves exactly what they read.

use journal_core::cbor::{self, Value};
use journal_core::fields::{get_bytes, get_id, get_text, optional_text};
use journal_core::journal::{Approval, JournalFacts, Quorum, ReasonCode, Role, quorum_digest};
use journal_core::{Id, PublicKey, SecretKey, Signature};
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::hex::{from_typed_hex, to_hex};
use crate::sign::random_32;
use crate::write::{Writer, write_as};

pub const PROPOSE_PREFIX: &str = "jrnl-propose:";
pub const APPROVE_PREFIX: &str = "jrnl-approve:";

/// Pasted blocks are checked against this before anything is read.
const MAX_BLOCK_CHARS: usize = 4096;

const NONCE_LEN: usize = 16;

/// What a proposal does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminChange {
    Add(Id),
    Remove { target: Id, reason: ReasonCode },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub journal: Id,
    pub change: AdminChange,
    /// Makes each proposal its own action, so approvals can't be replayed.
    pub nonce: [u8; NONCE_LEN],
}

mod key {
    pub const JOURNAL: u64 = 0;
    pub const KIND: u64 = 1;
    pub const TARGET: u64 = 2;
    pub const REASON: u64 = 3;
    pub const NONCE: u64 = 4;
    pub const DIGEST: u64 = 5;
    pub const ADMIN: u64 = 6;
    pub const SIGNER: u64 = 7;
    pub const SIG: u64 = 8;
}

impl Proposal {
    pub fn new(journal: Id, change: AdminChange) -> Result<Proposal, DaemonError> {
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&random_32()?[..NONCE_LEN]);
        Ok(Proposal {
            journal,
            change,
            nonce,
        })
    }

    pub fn facts(&self, approvals: Vec<Approval>) -> JournalFacts {
        let quorum = Some(Quorum {
            nonce: self.nonce,
            approvals,
        });
        match self.change {
            AdminChange::Add(target) => JournalFacts::RoleGrant {
                target,
                role: Role::Admin,
                quorum,
            },
            AdminChange::Remove { target, reason } => JournalFacts::RoleRevoke {
                target,
                role: Role::Admin,
                reason: Some(reason),
                quorum,
            },
        }
    }

    /// The copy-and-paste form of an admin change proposed in the journal.
    pub fn from_facts(journal: Id, facts: &JournalFacts) -> Option<Proposal> {
        let (change, quorum) = match facts {
            JournalFacts::RoleGrant {
                target,
                role: Role::Admin,
                quorum,
            } => (AdminChange::Add(*target), quorum),
            JournalFacts::RoleRevoke {
                target,
                role: Role::Admin,
                reason: Some(reason),
                quorum,
            } => (
                AdminChange::Remove {
                    target: *target,
                    reason: *reason,
                },
                quorum,
            ),
            _ => return None,
        };
        Some(Proposal {
            journal,
            change,
            nonce: quorum.as_ref()?.nonce,
        })
    }

    /// The hash each approval signs.
    pub fn digest(&self) -> Result<Id, DaemonError> {
        let facts = self.facts(Vec::new());
        quorum_digest(facts.entry_type(), &facts.to_value()).ok_or(DaemonError::BadBlock)
    }

    pub fn target(&self) -> Id {
        match self.change {
            AdminChange::Add(target) | AdminChange::Remove { target, .. } => target,
        }
    }

    pub fn to_block(&self) -> Result<String, DaemonError> {
        let (kind, reason) = match self.change {
            AdminChange::Add(_) => ("add_admin", None),
            AdminChange::Remove { reason, .. } => ("remove_admin", Some(reason)),
        };
        let mut pairs = vec![
            (Value::Uint(key::JOURNAL), id_bytes(&self.journal)),
            (Value::Uint(key::KIND), Value::Text(kind.to_string())),
            (Value::Uint(key::TARGET), id_bytes(&self.target())),
            (Value::Uint(key::NONCE), Value::Bytes(self.nonce.to_vec())),
        ];
        if let Some(reason) = reason {
            pairs.push((
                Value::Uint(key::REASON),
                Value::Text(reason.name().to_string()),
            ));
        }
        block(PROPOSE_PREFIX, Value::Map(pairs))
    }

    pub fn from_block(text: &str) -> Result<Proposal, DaemonError> {
        let map = read_block(PROPOSE_PREFIX, text)?;
        let bad = |_| DaemonError::BadBlock;
        let journal = get_id(&map, key::JOURNAL).map_err(bad)?;
        let target = get_id(&map, key::TARGET).map_err(bad)?;
        let nonce: [u8; NONCE_LEN] = get_bytes(&map, key::NONCE)
            .map_err(bad)?
            .try_into()
            .map_err(|_| DaemonError::BadBlock)?;
        let reason = optional_text(&map, key::REASON).map_err(bad)?;
        let change = match (get_text(&map, key::KIND).map_err(bad)?, reason) {
            ("add_admin", None) => AdminChange::Add(target),
            ("remove_admin", Some(reason)) => AdminChange::Remove {
                target,
                reason: ReasonCode::from_name(reason).map_err(|_| DaemonError::BadBlock)?,
            },
            _ => return Err(DaemonError::BadBlock),
        };
        Ok(Proposal {
            journal,
            change,
            nonce,
        })
    }
}

/// Approve a proposal as `admin`, signing with your app device. Returns
/// the block to send back.
pub fn approve(proposal: &Proposal, admin: Id, device: &SecretKey) -> Result<String, DaemonError> {
    let digest = proposal.digest()?;
    let entry_type = proposal.facts(Vec::new()).entry_type();
    let sig = device.sign_approval(&proposal.journal, entry_type, &digest);
    let pairs = vec![
        (Value::Uint(key::JOURNAL), id_bytes(&proposal.journal)),
        (Value::Uint(key::DIGEST), id_bytes(&digest)),
        (Value::Uint(key::ADMIN), id_bytes(&admin)),
        (
            Value::Uint(key::SIGNER),
            Value::Bytes(device.public_key().as_bytes().to_vec()),
        ),
        (Value::Uint(key::SIG), Value::Bytes(sig.as_bytes().to_vec())),
    ];
    block(APPROVE_PREFIX, Value::Map(pairs))
}

/// Read an approval block for this proposal. It must be for this journal
/// and this exact action, with a good signature. Whether the admin and
/// their device still count, core decides when the entry is judged.
pub fn read_approval(proposal: &Proposal, text: &str) -> Result<Approval, DaemonError> {
    let map = read_block(APPROVE_PREFIX, text)?;
    let bad = |_| DaemonError::BadBlock;
    let journal = get_id(&map, key::JOURNAL).map_err(bad)?;
    let digest = get_id(&map, key::DIGEST).map_err(bad)?;
    if journal != proposal.journal || digest != proposal.digest()? {
        return Err(DaemonError::NotThisProposal);
    }
    let admin = get_id(&map, key::ADMIN).map_err(bad)?;
    let signer = PublicKey::from_bytes(get_bytes(&map, key::SIGNER).map_err(bad)?).map_err(bad)?;
    let sig = Signature::from_bytes(get_bytes(&map, key::SIG).map_err(bad)?).map_err(bad)?;
    let entry_type = proposal.facts(Vec::new()).entry_type();
    signer
        .verify_approval(&journal, entry_type, &digest, &sig)
        .map_err(|_| DaemonError::BadBlock)?;
    Ok(Approval { admin, signer, sig })
}

/// How many other admins must approve: more than half of all admins agree,
/// and the one who does it counts as one (SPEC §6.9).
pub fn approvals_needed(store: &JournalStore) -> usize {
    let admins = store.state().current().admins.len();
    (admins / 2 + 1).saturating_sub(1)
}

/// Sign the action with these approvals.
pub fn finish(
    writer: &mut Writer<'_>,
    proposal: &Proposal,
    approvals: Vec<Approval>,
) -> Result<Id, DaemonError> {
    if proposal.journal != writer.store.id() {
        return Err(DaemonError::NotThisProposal);
    }
    write_as(writer, &proposal.facts(approvals), None)
}

fn id_bytes(id: &Id) -> Value {
    Value::Bytes(id.to_bytes().to_vec())
}

fn block(prefix: &str, value: Value) -> Result<String, DaemonError> {
    let bytes = cbor::encode(&value).map_err(|_| DaemonError::BadBlock)?;
    Ok(format!("{prefix}{}", to_hex(&bytes)))
}

/// The map in a pasted block. Spaces and line breaks from chat apps are
/// dropped; the size is checked first.
fn read_block(prefix: &str, text: &str) -> Result<Value, DaemonError> {
    if text.len() > MAX_BLOCK_CHARS {
        return Err(DaemonError::BadBlock);
    }
    let joined: String = text.split_whitespace().collect();
    let hex = joined.strip_prefix(prefix).ok_or(DaemonError::BadBlock)?;
    let bytes = from_typed_hex(hex).ok_or(DaemonError::BadBlock)?;
    let value = cbor::decode(&bytes).map_err(|_| DaemonError::BadBlock)?;
    match value {
        Value::Map(_) => Ok(value),
        _ => Err(DaemonError::BadBlock),
    }
}
