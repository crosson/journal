use std::fmt;
use std::io;

use journal_core::{EntryError, JournalError, SeedError};
use journal_store::StoreError;

/// Why a command failed. Each one prints as a short, plain message.
#[derive(Debug)]
pub enum CliError {
    /// The words typed don't make a command we know.
    Usage(String),
    NoHome,
    AlreadySetUp,
    NotSetUp,
    NoRandomness,
    BadSeedFile(SeedError),
    /// A file under `me/<branch>/` is damaged.
    BadMeFile(u32),
    Entry(EntryError),
    /// The journal refused our own new entry.
    Refused(JournalError),
    /// Our own new entry was not accepted right away.
    NotAccepted,
    NoSuchJournal(String),
    /// No topic or entry starts with what was typed.
    NotFound(String),
    /// More than one journal matches what was typed.
    TooManyMatches(String),
    /// A journal here with no identity of yours in it.
    NotYours(String),
    Io(io::ErrorKind),
    Store(StoreError),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(text) => write!(f, "{text} (try: journal help)"),
            CliError::NoHome => f.write_str("can't find your home folder; use --home DIR"),
            CliError::AlreadySetUp => f.write_str("this home is already set up"),
            CliError::NotSetUp => f.write_str("this home is not set up yet; run: journal init"),
            CliError::NoRandomness => f.write_str("the system could not give us random bytes"),
            CliError::BadSeedFile(error) => write!(f, "the seed file is damaged: {error}"),
            CliError::BadMeFile(branch) => write!(f, "the files for identity {branch} are damaged"),
            CliError::Entry(error) => write!(f, "could not make the entry: {error}"),
            CliError::Refused(error) => write!(f, "the journal refused this: {error}"),
            CliError::NotAccepted => f.write_str("the journal did not accept this"),
            CliError::NoSuchJournal(which) => write!(f, "no journal called '{which}'"),
            CliError::NotFound(which) => write!(f, "nothing matches '{which}'"),
            CliError::TooManyMatches(which) => {
                write!(
                    f,
                    "more than one journal matches '{which}'; type more of its ID"
                )
            }
            CliError::NotYours(which) => write!(f, "you have no identity in '{which}'"),
            CliError::Io(kind) => write!(f, "file error: {kind}"),
            CliError::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        CliError::Io(error.kind())
    }
}

impl From<StoreError> for CliError {
    fn from(error: StoreError) -> Self {
        CliError::Store(error)
    }
}
