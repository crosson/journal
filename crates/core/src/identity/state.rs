//! What we know about one identity after reading its log (SPEC §4.3).

use crate::derive::next_root_hash;
use crate::error::IdentityError;
use crate::id::Id;
use crate::identity::cert::DeviceCert;
use crate::identity::facts::IdentityFacts;
use crate::keys::PublicKey;
use crate::signed::SignedEnvelope;

/// A device cert, and its revocation if there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertRecord {
    /// The cert's ID is the ID of the entry that made it.
    pub id: Id,
    pub cert: DeviceCert,
    /// The revocation's cut: the last good entries signed by this device.
    pub revoked: Option<Vec<Id>>,
}

/// Why the line stopped where it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogStatus {
    /// Normal. More entries may still arrive.
    Open,
    /// The owner retired this identity. Nothing after counts.
    Retired { cut: Vec<Id> },
    /// Two or more entries signed by the current root claim the same slot: proof
    /// the root key was copied. A rotation at this slot would settle it.
    RootCopied { seq: u64, ids: Vec<Id> },
    /// Two or more entries signed by the next root claim the same slot. Only the
    /// seed can make them, so the identity is frozen (SPEC §4.6).
    Disputed { seq: u64, ids: Vec<Id> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityState {
    pub id: Id,
    pub root: PublicKey,
    pub next_root_hash: Id,
    /// The last entry on the line, and its time.
    pub head: Id,
    pub head_seq: u64,
    pub head_ts: u64,
    pub certs: Vec<CertRecord>,
    /// The latest `id.profile` entry. Its words are in its body.
    pub profile: Option<Id>,
    pub status: LogStatus,
    /// Entries that broke a rule, sorted by ID.
    pub rejected: Vec<(Id, IdentityError)>,
    /// Entries not on the line yet, e.g. waiting for a missing earlier entry. Sorted.
    pub not_placed: Vec<Id>,
}

impl IdentityState {
    pub fn new(inception: &SignedEnvelope, root: PublicKey, next_root_hash: Id) -> Self {
        IdentityState {
            id: inception.id,
            root,
            next_root_hash,
            head: inception.id,
            head_seq: 0,
            head_ts: inception.envelope.ts,
            certs: Vec::new(),
            profile: None,
            status: LogStatus::Open,
            rejected: Vec::new(),
            not_placed: Vec::new(),
        }
    }

    /// Is `key` the pre-committed next root key?
    pub fn is_next_root(&self, key: &PublicKey) -> bool {
        next_root_hash(key) == self.next_root_hash
    }

    pub fn cert(&self, id: &Id) -> Option<&CertRecord> {
        self.certs.iter().find(|record| record.id == *id)
    }

    /// Check one entry against the state as it is now, without changing anything.
    pub fn check_next(
        &self,
        entry: &SignedEnvelope,
        facts: &IdentityFacts,
    ) -> Result<(), IdentityError> {
        if entry.envelope.ts < self.head_ts {
            return Err(IdentityError::TimeWentBack);
        }
        check_signer(self, &entry.envelope.signer, facts)?;
        match facts {
            IdentityFacts::Inception { .. } => Err(IdentityError::InceptionNotFirst),
            IdentityFacts::DeviceRevoke { cert, .. } => match self.cert(cert) {
                None => Err(IdentityError::UnknownCert),
                Some(record) if record.revoked.is_some() => Err(IdentityError::CertAlreadyRevoked),
                Some(_) => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// Put a checked entry on the line.
    pub fn apply(&mut self, entry: &SignedEnvelope, facts: IdentityFacts) {
        self.head = entry.id;
        self.head_seq = entry.envelope.seq;
        self.head_ts = entry.envelope.ts;
        match facts {
            IdentityFacts::Rotate {
                new_root_pub,
                next_root_hash,
            } => {
                self.root = new_root_pub;
                self.next_root_hash = next_root_hash;
            }
            IdentityFacts::Retire { cut } => self.status = LogStatus::Retired { cut },
            IdentityFacts::DeviceCert(cert) => self.certs.push(CertRecord {
                id: entry.id,
                cert,
                revoked: None,
            }),
            IdentityFacts::DeviceRevoke { cert, cut } => {
                if let Some(record) = self.certs.iter_mut().find(|r| r.id == cert) {
                    record.revoked = Some(cut);
                }
            }
            IdentityFacts::Profile => self.profile = Some(entry.id),
            IdentityFacts::Inception { .. } => {}
        }
    }
}

/// A rotation is signed by the new root. A retire may be signed by the current
/// root or the next one. Everything else is signed by the current root.
fn check_signer(
    state: &IdentityState,
    signer: &PublicKey,
    facts: &IdentityFacts,
) -> Result<(), IdentityError> {
    let ok = match facts {
        IdentityFacts::Rotate { new_root_pub, .. } => {
            signer == new_root_pub && state.is_next_root(new_root_pub)
        }
        IdentityFacts::Retire { .. } => *signer == state.root || state.is_next_root(signer),
        _ => *signer == state.root,
    };
    if !ok {
        return Err(IdentityError::WrongSigner);
    }
    Ok(())
}
