use ed25519_dalek::{Signer, SigningKey, VerifyingKey};

use crate::error::EntryError;
use crate::id::Id;
use crate::registry::{LABEL_APPROVAL, LABEL_CHALLENGE, LABEL_ENTRY, LABEL_INVITE};

pub const PUBLIC_KEY_LEN: usize = 32;
pub const SIGNATURE_LEN: usize = 64;

/// An Ed25519 public key, as raw bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicKey([u8; PUBLIC_KEY_LEN]);

/// An Ed25519 signature, as raw bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature([u8; SIGNATURE_LEN]);

/// An Ed25519 secret key. No Debug, so it can't end up in logs.
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// Make a key from 32 secret bytes. The caller supplies the randomness.
    pub fn from_bytes(bytes: &[u8; 32]) -> SecretKey {
        SecretKey(SigningKey::from_bytes(bytes))
    }

    pub fn public_key(&self) -> PublicKey {
        PublicKey(self.0.verifying_key().to_bytes())
    }

    /// Sign an entry Id under the entry label. We always sign the Id, never the raw entry.
    pub fn sign_entry_id(&self, id: &Id) -> Signature {
        let message = labeled(LABEL_ENTRY, &id.to_bytes());
        Signature(self.0.sign(&message).to_bytes())
    }

    /// An admin's yes to one quorum action: `digest` is the hash of its facts
    /// with `approvals` left out (SPEC §6.9).
    pub fn sign_approval(&self, journal: &Id, entry_type: &str, digest: &Id) -> Signature {
        let message = labeled(LABEL_APPROVAL, &approval_data(journal, entry_type, digest));
        Signature(self.0.sign(&message).to_bytes())
    }

    /// Answer a private journal login challenge (SPEC §14.7).
    pub fn sign_challenge(&self, challenge: &Challenge) -> Signature {
        let message = labeled(LABEL_CHALLENGE, &challenge.data());
        Signature(self.0.sign(&message).to_bytes())
    }

    /// Sign with an invite key: lets `identity` join `journal` (SPEC §6.6).
    pub fn sign_invite(&self, journal: &Id, identity: &Id) -> Signature {
        let message = labeled(LABEL_INVITE, &invite_data(journal, identity));
        Signature(self.0.sign(&message).to_bytes())
    }
}

impl PublicKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<PublicKey, EntryError> {
        let array: [u8; PUBLIC_KEY_LEN] = bytes.try_into().map_err(|_| EntryError::BadKeyLength)?;
        Ok(PublicKey(array))
    }

    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.0
    }

    /// Check an entry signature. Uses strict checking to block altered signatures.
    pub fn verify_entry_id(&self, id: &Id, signature: &Signature) -> Result<(), EntryError> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| EntryError::BadPublicKey)?;
        let sig = ed25519_dalek::Signature::from_bytes(&signature.0);
        let message = labeled(LABEL_ENTRY, &id.to_bytes());
        key.verify_strict(&message, &sig)
            .map_err(|_| EntryError::BadSignature)
    }
}

impl PublicKey {
    /// Check an approval made by `sign_approval`.
    pub fn verify_approval(
        &self,
        journal: &Id,
        entry_type: &str,
        digest: &Id,
        signature: &Signature,
    ) -> Result<(), EntryError> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| EntryError::BadPublicKey)?;
        let sig = ed25519_dalek::Signature::from_bytes(&signature.0);
        let message = labeled(LABEL_APPROVAL, &approval_data(journal, entry_type, digest));
        key.verify_strict(&message, &sig)
            .map_err(|_| EntryError::BadSignature)
    }

    /// Check an invite signature made by `sign_invite`.
    pub fn verify_invite(
        &self,
        journal: &Id,
        identity: &Id,
        signature: &Signature,
    ) -> Result<(), EntryError> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| EntryError::BadPublicKey)?;
        let sig = ed25519_dalek::Signature::from_bytes(&signature.0);
        let message = labeled(LABEL_INVITE, &invite_data(journal, identity));
        key.verify_strict(&message, &sig)
            .map_err(|_| EntryError::BadSignature)
    }
}

impl PublicKey {
    /// Check a login answer made by `sign_challenge`.
    pub fn verify_challenge(
        &self,
        challenge: &Challenge,
        signature: &Signature,
    ) -> Result<(), EntryError> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| EntryError::BadPublicKey)?;
        let sig = ed25519_dalek::Signature::from_bytes(&signature.0);
        let message = labeled(LABEL_CHALLENGE, &challenge.data());
        key.verify_strict(&message, &sig)
            .map_err(|_| EntryError::BadSignature)
    }
}

/// What one side signs to log in to a private journal (SPEC §14.7): the
/// other side's nonce and node ID, and its own. The node IDs tie the answer
/// to this one connection, so it can't be relayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Challenge<'a> {
    pub journal: &'a Id,
    pub their_nonce: &'a [u8; 32],
    pub own_nonce: &'a [u8; 32],
    pub their_node: &'a [u8; 32],
    pub own_node: &'a [u8; 32],
}

impl Challenge<'_> {
    /// Fixed lengths throughout, so no field can pass for another.
    fn data(&self) -> Vec<u8> {
        let mut data = self.journal.to_bytes().to_vec();
        for part in [
            self.their_nonce,
            self.own_nonce,
            self.their_node,
            self.own_node,
        ] {
            data.extend_from_slice(part);
        }
        data
    }
}

impl Signature {
    pub fn from_bytes(bytes: &[u8]) -> Result<Signature, EntryError> {
        let array: [u8; SIGNATURE_LEN] = bytes
            .try_into()
            .map_err(|_| EntryError::BadSignatureLength)?;
        Ok(Signature(array))
    }

    pub fn as_bytes(&self) -> &[u8; SIGNATURE_LEN] {
        &self.0
    }
}

/// Journal ID and digest have fixed lengths, so the type name between them
/// can't be confused with either.
fn approval_data(journal: &Id, entry_type: &str, digest: &Id) -> Vec<u8> {
    let mut data = journal.to_bytes().to_vec();
    data.extend_from_slice(entry_type.as_bytes());
    data.extend_from_slice(&digest.to_bytes());
    data
}

fn invite_data(journal: &Id, identity: &Id) -> Vec<u8> {
    let mut data = journal.to_bytes().to_vec();
    data.extend_from_slice(&identity.to_bytes());
    data
}

/// The bytes we really sign: label, a zero byte, then the data (SPEC §13.1).
/// The label stops a signature made for one purpose being used for another.
fn labeled(label: &[u8], data: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(label.len() + 1 + data.len());
    message.extend_from_slice(label);
    message.push(0);
    message.extend_from_slice(data);
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn crypto_vector(name: &str) -> Vec<u8> {
        let file = include_str!("../../../tests/vectors/crypto.txt");
        let line = file
            .lines()
            .find(|line| line.starts_with(&format!("{name} =")))
            .unwrap();
        from_hex(line.split_once('=').unwrap().1.trim())
    }

    // RFC 8032 test 1 signs an empty message, so we test the library directly.
    #[test]
    fn rfc8032_test_1() {
        let seed: [u8; 32] = crypto_vector("ed25519_secret").try_into().unwrap();
        let key = SecretKey::from_bytes(&seed);
        let sig = key.0.sign(b"").to_bytes();
        assert_eq!(sig.to_vec(), crypto_vector("ed25519_sig"));
        let public = key.public_key();
        let verifying = VerifyingKey::from_bytes(public.as_bytes()).unwrap();
        let sig = ed25519_dalek::Signature::from_bytes(&sig);
        assert!(verifying.verify_strict(b"", &sig).is_ok());
    }

    #[test]
    fn sign_and_verify_entry_id() {
        let key = SecretKey::from_bytes(&[1u8; 32]);
        let id = Id::hash_of(b"entry");
        let sig = key.sign_entry_id(&id);
        assert_eq!(key.public_key().verify_entry_id(&id, &sig), Ok(()));
        let other = Id::hash_of(b"other");
        assert_eq!(
            key.public_key().verify_entry_id(&other, &sig),
            Err(EntryError::BadSignature)
        );
    }

    #[test]
    fn labeled_message_layout() {
        assert_eq!(labeled(b"ab", &[7, 8]), vec![b'a', b'b', 0, 7, 8]);
        assert_eq!(&labeled(LABEL_ENTRY, &[])[..], b"jrnl entry v1\0");
    }

    /// A signature over the bare Id, with no label, must not pass.
    #[test]
    fn unlabeled_signature_is_refused() {
        let key = SecretKey::from_bytes(&[1u8; 32]);
        let id = Id::hash_of(b"entry");
        let bare = Signature(key.0.sign(&id.to_bytes()).to_bytes());
        assert_eq!(
            key.public_key().verify_entry_id(&id, &bare),
            Err(EntryError::BadSignature)
        );
    }

    /// A signature made under some other label must not pass as an entry signature.
    #[test]
    fn other_label_signature_is_refused() {
        let key = SecretKey::from_bytes(&[1u8; 32]);
        let id = Id::hash_of(b"entry");
        for label in [
            &b"jrnl challenge v1"[..],
            b"jrnl approval v1",
            b"jrnl entry v2",
            b"",
        ] {
            let message = labeled(label, &id.to_bytes());
            let sig = Signature(key.0.sign(&message).to_bytes());
            assert_eq!(
                key.public_key().verify_entry_id(&id, &sig),
                Err(EntryError::BadSignature),
                "{label:?}"
            );
        }
    }
}
