use crate::error::EntryError;
use crate::registry::HASH_BLAKE3;

/// Bytes in an Id on the wire: one hash tag byte plus a 32-byte digest.
pub const ID_LEN: usize = 33;

/// The hash of an entry or body. Everything is named by its hash (SPEC §13.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id {
    tag: u8,
    digest: [u8; 32],
}

impl Id {
    /// Hash some bytes with BLAKE3.
    pub fn hash_of(bytes: &[u8]) -> Id {
        Id {
            tag: HASH_BLAKE3,
            digest: *blake3::hash(bytes).as_bytes(),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Id, EntryError> {
        let Some((tag, digest)) = bytes.split_first() else {
            return Err(EntryError::BadIdLength);
        };
        let digest: [u8; 32] = digest.try_into().map_err(|_| EntryError::BadIdLength)?;
        if *tag != HASH_BLAKE3 {
            return Err(EntryError::UnknownHashAlg);
        }
        Ok(Id { tag: *tag, digest })
    }

    pub fn to_bytes(&self) -> [u8; ID_LEN] {
        let mut out = [0u8; ID_LEN];
        out[0] = self.tag;
        out[1..].copy_from_slice(&self.digest);
        out
    }

    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
}
