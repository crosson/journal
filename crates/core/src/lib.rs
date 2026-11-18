#![forbid(unsafe_code)]

pub mod body;
pub mod cbor;
pub mod envelope;
pub mod error;
mod fields;
pub mod id;
pub mod keys;
pub mod limits;
pub mod registry;
pub mod signed;

pub use body::{Body, check_body};
pub use envelope::Envelope;
pub use error::{CborError, EntryError};
pub use id::Id;
pub use keys::{PublicKey, SecretKey, Signature};
pub use signed::{SignedEnvelope, open_envelope, sign_envelope};
