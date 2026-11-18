//! Reading and checking the facts of each identity log entry type (SPEC §13.2).

use crate::cbor::Value;
use crate::envelope::Envelope;
use crate::error::IdentityError;
use crate::fields::{get_id, get_id_list, get_public_key, id_value};
use crate::id::Id;
use crate::identity::cert::DeviceCert;
use crate::keys::PublicKey;
use crate::registry::{
    ID_DEVICE_CERT, ID_DEVICE_REVOKE, ID_INCEPTION, ID_PROFILE, ID_RETIRE, ID_ROTATE,
    device_revoke_key, inception_key, retire_key, rotate_key,
};

/// The facts of one identity log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityFacts {
    Inception {
        root_pub: PublicKey,
        next_root_hash: Id,
    },
    Rotate {
        new_root_pub: PublicKey,
        next_root_hash: Id,
    },
    Retire {
        cut: Vec<Id>,
    },
    DeviceCert(DeviceCert),
    DeviceRevoke {
        cert: Id,
        cut: Vec<Id>,
    },
    /// A profile has no facts. Its name and bio are words, in the body.
    Profile,
}

impl IdentityFacts {
    pub fn entry_type(&self) -> &'static str {
        match self {
            IdentityFacts::Inception { .. } => ID_INCEPTION,
            IdentityFacts::Rotate { .. } => ID_ROTATE,
            IdentityFacts::Retire { .. } => ID_RETIRE,
            IdentityFacts::DeviceCert(_) => ID_DEVICE_CERT,
            IdentityFacts::DeviceRevoke { .. } => ID_DEVICE_REVOKE,
            IdentityFacts::Profile => ID_PROFILE,
        }
    }

    /// Only a profile has words, so only a profile has a body.
    pub fn has_body(&self) -> bool {
        matches!(self, IdentityFacts::Profile)
    }

    pub fn to_value(&self) -> Value {
        match self {
            IdentityFacts::Inception {
                root_pub,
                next_root_hash,
            } => key_pair(
                (inception_key::ROOT_PUB, key_value(root_pub)),
                (inception_key::NEXT_ROOT_HASH, id_value(next_root_hash)),
            ),
            IdentityFacts::Rotate {
                new_root_pub,
                next_root_hash,
            } => key_pair(
                (rotate_key::NEW_ROOT_PUB, key_value(new_root_pub)),
                (rotate_key::NEXT_ROOT_HASH, id_value(next_root_hash)),
            ),
            IdentityFacts::Retire { cut } => {
                Value::Map(vec![(Value::Uint(retire_key::CUT), id_list(cut))])
            }
            IdentityFacts::DeviceCert(cert) => cert.to_value(),
            IdentityFacts::DeviceRevoke { cert, cut } => key_pair(
                (device_revoke_key::CERT, id_value(cert)),
                (device_revoke_key::CUT, id_list(cut)),
            ),
            IdentityFacts::Profile => Value::Map(Vec::new()),
        }
    }
}

/// Read an identity entry's facts and check every rule that needs only this entry.
/// Rules that need the rest of the log come later.
pub fn read_identity_facts(envelope: &Envelope) -> Result<IdentityFacts, IdentityError> {
    if envelope.type_version != 1 {
        return Err(IdentityError::UnknownTypeVersion);
    }
    let facts = &envelope.facts;
    let read = match envelope.entry_type.as_str() {
        ID_INCEPTION => IdentityFacts::Inception {
            root_pub: get_public_key(facts, inception_key::ROOT_PUB)?,
            next_root_hash: get_id(facts, inception_key::NEXT_ROOT_HASH)?,
        },
        ID_ROTATE => IdentityFacts::Rotate {
            new_root_pub: get_public_key(facts, rotate_key::NEW_ROOT_PUB)?,
            next_root_hash: get_id(facts, rotate_key::NEXT_ROOT_HASH)?,
        },
        ID_RETIRE => IdentityFacts::Retire {
            cut: get_id_list(facts, retire_key::CUT)?,
        },
        ID_DEVICE_CERT => IdentityFacts::DeviceCert(DeviceCert::from_value(facts)?),
        ID_DEVICE_REVOKE => IdentityFacts::DeviceRevoke {
            cert: get_id(facts, device_revoke_key::CERT)?,
            cut: get_id_list(facts, device_revoke_key::CUT)?,
        },
        ID_PROFILE => IdentityFacts::Profile,
        _ => return Err(IdentityError::NotAnIdentityType),
    };
    check_body_presence(&read, envelope)?;
    check_entry_rules(&read, envelope)?;
    Ok(read)
}

fn check_body_presence(read: &IdentityFacts, envelope: &Envelope) -> Result<(), IdentityError> {
    match (read.has_body(), envelope.body_hash.is_some()) {
        (true, false) => Err(IdentityError::BodyRequired),
        (false, true) => Err(IdentityError::BodyNotAllowed),
        _ => Ok(()),
    }
}

fn check_entry_rules(read: &IdentityFacts, envelope: &Envelope) -> Result<(), IdentityError> {
    match read {
        IdentityFacts::Inception { root_pub, .. } => check_inception(root_pub, envelope),
        IdentityFacts::DeviceCert(cert) => check_cert_time(cert, envelope),
        _ => Ok(()),
    }
}

/// Inception starts the log: the root key in it signs it, and nothing comes before it.
fn check_inception(root_pub: &PublicKey, envelope: &Envelope) -> Result<(), IdentityError> {
    if envelope.signer != *root_pub {
        return Err(IdentityError::SignerNotRoot);
    }
    if envelope.seq != 0 || !envelope.parents.is_empty() {
        return Err(IdentityError::InceptionNotFirst);
    }
    Ok(())
}

/// A cert that expires before it was made is never useful.
fn check_cert_time(cert: &DeviceCert, envelope: &Envelope) -> Result<(), IdentityError> {
    if cert.expires <= envelope.ts {
        return Err(IdentityError::CertAlreadyExpired);
    }
    Ok(())
}

fn key_value(key: &PublicKey) -> Value {
    Value::Bytes(key.as_bytes().to_vec())
}

fn id_list(ids: &[Id]) -> Value {
    Value::Array(ids.iter().map(id_value).collect())
}

fn key_pair(a: (u64, Value), b: (u64, Value)) -> Value {
    Value::Map(vec![(Value::Uint(a.0), a.1), (Value::Uint(b.0), b.1)])
}
