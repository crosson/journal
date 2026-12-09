#![forbid(unsafe_code)]

pub mod body;
pub mod cbor;
pub mod derive;
pub mod display;
pub mod envelope;
pub mod error;
pub mod fields;
pub mod hex;
pub mod id;
pub mod identity;
pub mod journal;
pub mod keys;
pub mod limits;
pub mod registry;
pub mod seed;
pub mod signed;
pub mod text;

pub use body::{Body, check_body};
pub use derive::{invite_key, next_root_hash, root_key};
pub use envelope::Envelope;
pub use error::{CborError, EntryError, IdentityError, JournalError, SeedError, TextError};
pub use id::Id;
pub use keys::{Challenge, PublicKey, SecretKey, Signature};
pub use seed::Seed;
pub use signed::{SignedEnvelope, open_envelope, sign_envelope};
/// Wipes secrets from memory when they are dropped (TODO.md: secrets).
pub use zeroize::{Zeroize, Zeroizing};
