use std::fmt;
use std::io;

use journal_core::{EntryError, SeedError};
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
