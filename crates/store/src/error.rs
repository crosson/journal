use std::fmt;
use std::io;

use journal_core::EntryError;

/// Why a store file could not be read or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    Io(io::ErrorKind),
    /// Another program already has this file open for writing.
    Locked,
    NotAJournalFile,
    UnknownFileVersion(u16),
    /// A record length is zero or too big, at this byte offset.
    BadLength(u64),
    /// A whole record that does not open, at this byte offset.
    BadEntry(u64, EntryError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(kind) => write!(f, "file error: {kind}"),
            StoreError::Locked => f.write_str("the file is in use by another program"),
            StoreError::NotAJournalFile => f.write_str("this is not a journal file"),
            StoreError::UnknownFileVersion(v) => write!(f, "unknown journal file version {v}"),
            StoreError::BadLength(at) => write!(f, "bad record length at byte {at}"),
            StoreError::BadEntry(at, error) => write!(f, "bad entry at byte {at}: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        StoreError::Io(error.kind())
    }
}
