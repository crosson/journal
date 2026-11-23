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
    BadSeedFile(SeedError),
    /// No topic or entry starts with what was typed.
    NotFound(String),
    /// More than one entry matches what was typed.
    TooManyMatches(String),
    BadLink(String),
    NoInviteInLink,
    NoSuchInvite,
    /// You already have this journal here.
    AlreadyHere,
    /// Joining a fork needs the journal it came from, with this ID.
    NeedParent(String),
    /// This many admins must agree; the CLI can't gather approvals.
    NeedsQuorum(usize),
    /// The snapshot would need more than 64 parts.
    TooMuchToCarry,
    /// No successor of this journal here with this ID.
    NotASuccessor(String),
    /// `import` is for journals you are in; use `join` first.
    JoinFirst,
    NoGenesisInExport,
    ManyJournalsInExport,
    /// A folder that is not empty and not an old export.
    NotAnExport(String),
    Io(io::ErrorKind),
    Daemon(DaemonError),
    Store(StoreError),
    BadNodeKeyFile,
    /// An older invite link, without the invite entry a network join needs.
    NoEntryInLink,
    NoPeersInLink,
    /// Not a node ID, or a node ID with a bad `@IP:PORT`.
    BadPeer(String),
    Network(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(text) => f.write_str(text),
            CliError::NoHome => f.write_str("can't find your home folder; use --home DIR"),
            CliError::AlreadySetUp => f.write_str("this home is already set up"),
            CliError::NotSetUp => f.write_str("this home is not set up yet; run: journal init"),
            CliError::BadSeedFile(error) => write!(f, "the seed file is damaged: {error}"),
            CliError::NotFound(which) => write!(f, "nothing matches '{which}'"),
            CliError::TooManyMatches(which) => {
                write!(
                    f,
                    "more than one thing matches '{which}'; type more of its ID"
                )
            }
            CliError::BadLink(link) => write!(f, "this is not a journal link: {link}"),
            CliError::NoInviteInLink => f.write_str("this link has no invite in it"),
            CliError::NoSuchInvite => f.write_str("the journal has no invite matching this link"),
            CliError::AlreadyHere => f.write_str("you already have this journal; use import"),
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
            CliError::NeedParent(id) => write!(
                f,
                "this is a fork; you need the journal it came from first ({id})"
            ),
            CliError::JoinFirst => f.write_str("you are not in this journal; join it first"),
            CliError::NoGenesisInExport => f.write_str("the export is missing the journal's start"),
            CliError::ManyJournalsInExport => f.write_str("the export holds more than one journal"),
            CliError::BadNodeKeyFile => f.write_str("the node key file is damaged"),
            CliError::NoEntryInLink => {
                f.write_str("this link is too old to join over the network; ask for a new one")
            }
            CliError::NoPeersInLink => {
                f.write_str("this link names no peers; add one with --via NODE_ID@IP:PORT")
            }
            CliError::BadPeer(text) => {
                write!(
                    f,
                    "not a peer: {text} (use NODE_ID, NODE_ID@IP:PORT, or IP:PORT with join)"
                )
            }
            CliError::Network(why) => write!(f, "{why}"),
            CliError::NotAnExport(dir) => {
                write!(
                    f,
                    "{dir} already has other files in it; pick an empty folder"
                )
            }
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
