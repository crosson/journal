//! Making root keys from a seed (SPEC §4.1). One seed covers many identities,
//! and each identity has a chain of root keys: root 0, root 1, root 2, …

use crate::id::Id;
use crate::keys::{PublicKey, SecretKey};
use crate::registry::{CONTEXT_INVITE_KEY, CONTEXT_ROOT_KEY, LABEL_NEXT_ROOT};
use crate::seed::Seed;
use zeroize::Zeroizing;

/// Root key number `root` of identity number `identity`. Both count from 0.
/// Root 0 is the key in the identity's inception.
pub fn root_key(seed: &Seed, identity: u32, root: u32) -> SecretKey {
    let mut input = Zeroizing::new(Vec::with_capacity(32 + 8));
    input.extend_from_slice(seed.as_bytes());
    input.extend_from_slice(&identity.to_be_bytes());
    input.extend_from_slice(&root.to_be_bytes());
    let bytes = Zeroizing::new(blake3::derive_key(CONTEXT_ROOT_KEY, &input));
    SecretKey::from_bytes(&bytes)
}

/// The pre-rotation commitment to a future root key. A rotation reveals the key,
/// and anyone can check it gives this hash.
pub fn next_root_hash(next_root: &PublicKey) -> Id {
    let mut message = Vec::with_capacity(LABEL_NEXT_ROOT.len() + 1 + 32);
    message.extend_from_slice(LABEL_NEXT_ROOT);
    message.push(0);
    message.extend_from_slice(next_root.as_bytes());
    Id::hash_of(&message)
}

/// The invite key made from an invite's random secret (SPEC §6.6).
pub fn invite_key(secret: &[u8; 32]) -> SecretKey {
    let bytes = Zeroizing::new(blake3::derive_key(CONTEXT_INVITE_KEY, secret));
    SecretKey::from_bytes(&bytes)
}
