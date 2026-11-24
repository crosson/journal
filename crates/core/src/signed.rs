//! Signing envelopes and opening signed ones.
//! Wire form: canonical envelope CBOR, then the 64-byte signature (SPEC §13.7).

use crate::cbor;
use crate::envelope::Envelope;
use crate::error::EntryError;
use crate::id::Id;
use crate::keys::{SIGNATURE_LEN, SecretKey, Signature};
use crate::limits::MAX_ENTRY_BYTES;

/// An envelope with its Id and a checked signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedEnvelope {
    pub envelope: Envelope,
    pub id: Id,
    pub signature: Signature,
    envelope_bytes: Vec<u8>,
}

impl SignedEnvelope {
    /// The wire bytes: envelope then signature.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.envelope_bytes.clone();
        out.extend_from_slice(self.signature.as_bytes());
        out
    }

    /// The exact envelope bytes the Id was made from.
    pub fn envelope_bytes(&self) -> &[u8] {
        &self.envelope_bytes
    }
}

/// Sign an envelope with the device key named in `signer`.
pub fn sign_envelope(envelope: Envelope, key: &SecretKey) -> Result<SignedEnvelope, EntryError> {
    envelope.check()?;
    if envelope.signer != key.public_key() {
        return Err(EntryError::SignerMismatch);
    }
    let envelope_bytes = envelope.encode()?;
    if envelope_bytes.len() > MAX_ENTRY_BYTES {
        return Err(EntryError::TooLarge);
    }
    let id = Id::hash_of(&envelope_bytes);
    let signature = key.sign_entry_id(&id);
    Ok(SignedEnvelope {
        envelope,
        id,
        signature,
        envelope_bytes,
    })
}

/// Decode signed envelope bytes and check the encoding, fields, and signature.
pub fn open_envelope(data: &[u8]) -> Result<SignedEnvelope, EntryError> {
    if data.len() > MAX_ENTRY_BYTES + SIGNATURE_LEN {
        return Err(EntryError::TooLarge);
    }
    let (value, used) = cbor::decode_prefix(data)?;
    let (envelope_bytes, sig_bytes) = data.split_at(used);
    if envelope_bytes.len() > MAX_ENTRY_BYTES {
        return Err(EntryError::TooLarge);
    }
    let signature = Signature::from_bytes(sig_bytes)?;
    let envelope = Envelope::from_value(&value)?;
    let id = Id::hash_of(envelope_bytes);
    envelope.signer.verify_entry_id(&id, &signature)?;
    Ok(SignedEnvelope {
        envelope,
        id,
        signature,
        envelope_bytes: envelope_bytes.to_vec(),
    })
}
