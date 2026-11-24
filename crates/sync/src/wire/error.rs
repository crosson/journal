use std::fmt;

use journal_core::{CborError, EntryError};

/// Why a message can't be read. Any of these means the peer misbehaved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireError {
    TooBig,
    Cbor(CborError),
    Field(EntryError),
    UnknownKind(u64),
    TooMany,
    /// A message we built ourselves broke a cap; a bug on our side.
    CantSend,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::TooBig => write!(f, "message is too big"),
            WireError::Cbor(error) => write!(f, "bad message encoding: {error}"),
            WireError::Field(error) => write!(f, "bad message field: {error}"),
            WireError::UnknownKind(kind) => write!(f, "unknown message kind {kind}"),
            WireError::TooMany => write!(f, "message has too many items"),
            WireError::CantSend => write!(f, "message is over a limit"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<CborError> for WireError {
    fn from(error: CborError) -> Self {
        WireError::Cbor(error)
    }
}

impl From<EntryError> for WireError {
    fn from(error: EntryError) -> Self {
        WireError::Field(error)
    }
}
