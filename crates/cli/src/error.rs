use std::fmt;
use std::io;

use journal_core::SeedError;
use journal_daemon::DaemonError;
use journal_store::StoreError;

/// Why a command failed. Each one prints as a short, plain message.
#[derive(Debug)]
pub enum CliError {
    /// The words typed don't make a command we know.
    Usage(String),
    NoHome,
    AlreadySetUp,
    NotSetUp,
    /// The app sealed this home's seed with a passphrase.
    SeedSealed,
    BadSeedFile(SeedError),
    /// No topic or entry starts with what was typed.
    NotFound(String),
    /// More than one entry matches what was typed.
    TooManyMatches(String),
    BadLink(String),
    /// This many admins must agree; the CLI can't gather approvals.
    NeedsQuorum(usize),
    /// The snapshot would need more than 64 parts.
    TooMuchToCarry,
    /// No successor of this journal here with this ID.
    NotASuccessor(String),
    Io(io::ErrorKind),
    Daemon(DaemonError),
    Store(StoreError),
    Network(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(text) => f.write_str(text),
            CliError::NoHome => f.write_str("can't find your home folder; use --home DIR"),
            CliError::AlreadySetUp => f.write_str("this home is already set up"),
            CliError::NotSetUp => f.write_str("this home is not set up yet; run: journal init"),
            CliError::SeedSealed => f.write_str(
                "the app protects this home's seed with a passphrase; do this in the app",
            ),
            CliError::BadSeedFile(error) => write!(f, "the seed file is damaged: {error}"),
            CliError::NotFound(which) => write!(f, "nothing matches '{which}'"),
            CliError::TooManyMatches(which) => {
                write!(
                    f,
                    "more than one thing matches '{which}'; type more of its ID"
                )
            }
            CliError::BadLink(link) => write!(f, "this is not a journal link: {link}"),
            CliError::NeedsQuorum(n) => write!(
                f,
                "this needs {n} admins to agree; the CLI can't gather approvals yet"
            ),
            CliError::NotASuccessor(id) => write!(
                f,
                "'{id}' is not a successor of this journal here; start one with successor"
            ),
            CliError::TooMuchToCarry => {
                f.write_str("that is too much to carry; try fewer months with --carry-months")
            }
            CliError::Network(why) => write!(f, "{why}"),
            CliError::Io(kind) => write!(f, "file error: {kind}"),
            CliError::Store(error) => write!(f, "{error}"),
            CliError::Daemon(error) => write!(f, "{error}"),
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

impl From<journal_daemon::NodeError> for CliError {
    fn from(error: journal_daemon::NodeError) -> Self {
        CliError::Network(error.to_string())
    }
}

impl From<DaemonError> for CliError {
    fn from(error: DaemonError) -> Self {
        CliError::Daemon(error)
    }
}
