//! Making and signing new entries.

use std::time::{SystemTime, UNIX_EPOCH};

use journal_core::body::NONCE_LEN;
use journal_core::cbor::Value;
use journal_core::registry::{ENVELOPE_V1, SIG_ED25519};
use journal_core::{Body, Envelope, Id, PublicKey, SecretKey, SignedEnvelope, sign_envelope};

use crate::error::DaemonError;

/// Everything about a new entry except the parts this file fills in.
pub struct Draft {
    pub log: Option<Id>,
    pub author: Option<Id>,
    pub entry_type: String,
    pub facts: Value,
    pub seq: u64,
    pub prev: Option<Id>,
    pub parents: Vec<Id>,
    /// The words, if this type has a body.
    pub words: Option<Value>,
    /// The entry's time may not be earlier than this (SPEC §11).
    pub not_before: u64,
    /// The time to claim. None means now; only the demo tool picks one.
    pub time: Option<u64>,
}

/// A signed entry and its encoded body, if it has one.
pub struct Signed {
    pub entry: SignedEnvelope,
    pub body: Option<Vec<u8>>,
}

pub fn sign_draft(draft: Draft, key: &SecretKey) -> Result<Signed, DaemonError> {
    let sealed = seal_draft(draft, key.public_key())?;
    let entry = sign_envelope(sealed.envelope, key).map_err(DaemonError::Entry)?;
    Ok(Signed {
        entry,
        body: sealed.body,
    })
}

/// An entry ready to sign, and its encoded body, if it has one.
pub struct Sealed {
    pub envelope: Envelope,
    pub body: Option<Vec<u8>>,
}

/// Fill in a draft for this signer, without signing it. A browser signs
/// what the gateway seals (SPEC §4.4).
pub fn seal_draft(draft: Draft, signer: PublicKey) -> Result<Sealed, DaemonError> {
    let body = match draft.words {
        Some(content) => Some(
            Body {
                nonce: random_nonce()?,
                content,
            }
            .encode()
            .map_err(DaemonError::Entry)?,
        ),
        None => None,
    };
    let envelope = Envelope {
        version: ENVELOPE_V1,
        log: draft.log,
        entry_type: draft.entry_type,
        type_version: 1,
        author: draft.author,
        signer,
        alg: SIG_ED25519,
        seq: draft.seq,
        prev: draft.prev,
        parents: draft.parents,
        ts: draft.time.unwrap_or_else(now_ms).max(draft.not_before),
        facts: draft.facts,
        body_hash: body.as_deref().map(Id::hash_of),
        body_len: body
            .as_ref()
            .map_or(0, |b| u32::try_from(b.len()).unwrap_or(u32::MAX)),
    };
    envelope.check().map_err(DaemonError::Entry)?;
    Ok(Sealed { envelope, body })
}

/// Milliseconds since 1970, by this machine's clock.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// 32 random bytes, for a new secret key or invite secret.
pub fn random_32() -> Result<[u8; 32], DaemonError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| DaemonError::NoRandomness)?;
    Ok(bytes)
}

/// Random bytes so a deleted body can't be guessed from its hash.
fn random_nonce() -> Result<[u8; NONCE_LEN], DaemonError> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| DaemonError::NoRandomness)?;
    Ok(nonce)
}
