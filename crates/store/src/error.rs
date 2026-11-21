use std::fmt;
use std::io;

use journal_core::{EntryError, Id, JournalError};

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
    BodyTooLarge,
    /// A stored body that does not unpack or no longer matches its hash.
    BodyDamaged(Id),
    NotAnIdentityEntry,
    /// This entry belongs to a different journal.
    WrongJournal,
    /// This genesis is not a fork of that journal.
    NotAFork,
    NotASuccessor,
    /// The journal can't be read at all, e.g. its genesis doesn't check out.
    Journal(JournalError),
    /// The SQLite index failed, with SQLite's error code (-1 if none).
    Index(i32),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(kind) => write!(f, "file error: {kind}"),
            StoreError::Locked => f.write_str("the file is in use by another program"),
            StoreError::NotAJournalFile => f.write_str("this is not a journal file"),
            StoreError::NotAFork => f.write_str("this is not a fork of that journal"),
            StoreError::NotASuccessor => f.write_str("this journal does not continue another"),
            StoreError::UnknownFileVersion(v) => write!(f, "unknown journal file version {v}"),
            StoreError::BadLength(at) => write!(f, "bad record length at byte {at}"),
            StoreError::BadEntry(at, error) => write!(f, "bad entry at byte {at}: {error}"),
            StoreError::BodyTooLarge => f.write_str("body is too large"),
            StoreError::BodyDamaged(_) => f.write_str("a stored body is damaged"),
            StoreError::NotAnIdentityEntry => {
                f.write_str("this entry is not part of an identity log")
            }
            StoreError::WrongJournal => f.write_str("this entry belongs to a different journal"),
            StoreError::Journal(error) => write!(f, "journal can't be read: {error}"),
            StoreError::Index(code) => write!(f, "the search index failed (code {code})"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        StoreError::Io(error.kind())
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::SqliteFailure(failure, _) => StoreError::Index(failure.extended_code),
            _ => StoreError::Index(-1),
        }
    }
}
