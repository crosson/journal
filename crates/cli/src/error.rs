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
