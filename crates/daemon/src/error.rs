use std::fmt;
use std::io;

use journal_core::{EntryError, JournalError};
use journal_store::StoreError;

/// Why a daemon call failed. Each one prints as a short, plain message.
#[derive(Debug)]
pub enum DaemonError {
    NoRandomness,
    /// No seed in this home yet.
    NoSeed,
    /// The sealed seed file is damaged.
    BadSeedFile,
    /// The seal wouldn't open: a wrong passphrase, or a changed file.
    WrongPassphrase,
    ShortPassphrase,
    /// Those 24 words aren't the seed your identities came from.
    WrongWords,
    /// A file under `me/<branch>/` is damaged.
    BadMeFile(u32),
    Entry(EntryError),
    /// The journal refused our own new entry.
    Refused(JournalError),
    /// Our own new entry was not accepted right away.
    NotAccepted,
    NoSuchJournal(String),
    /// More than one journal matches what was typed.
    TooManyMatches(String),
    /// A journal here with no identity of yours in it.
    NotYours(String),
    NoSuchPost,
    /// Open admission with private visibility.
    OpenAndPrivate,
    /// Not a journal link.
    BadLink(String),
    /// A peer typed wrong.
    BadPeer(String),
    BadNodeKeyFile,
    /// The sync node could not start or serve.
    Network(String),
    /// This copy of the journal doesn't know which identity is yours.
    NoIdentity,
    /// A display name or bio that breaks the rules.
    BadProfile,
    /// Your settings could not be written out.
    BadSettings,
    /// A quote that is not a comment we have, nor this comment's post.
    NotAComment,
    Io(io::ErrorKind),
    Store(StoreError),
}

impl fmt::Display for DaemonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DaemonError::NoRandomness => f.write_str("the system could not give us random bytes"),
            DaemonError::NoSeed => f.write_str("there is no seed here yet"),
            DaemonError::BadSeedFile => f.write_str("the seed file is damaged"),
            DaemonError::WrongPassphrase => f.write_str("that passphrase doesn't open your seed"),
            DaemonError::WrongWords => {
                f.write_str("those aren't your 24 words; check each one, in order")
            }
            DaemonError::ShortPassphrase => f.write_str("a passphrase needs at least 8 characters"),
            DaemonError::BadMeFile(branch) => {
                write!(f, "the files for identity {branch} are damaged")
            }
            DaemonError::Entry(error) => write!(f, "could not make the entry: {error}"),
            DaemonError::Refused(error) => write!(f, "the journal refused this: {error}"),
            DaemonError::NotAccepted => f.write_str("the journal did not accept this"),
            DaemonError::NoSuchJournal(which) => write!(f, "no journal called '{which}'"),
            DaemonError::TooManyMatches(which) => write!(
                f,
                "more than one journal matches '{which}'; type more of its ID"
            ),
            DaemonError::NotYours(which) => write!(f, "you have no identity in '{which}'"),
            DaemonError::NoSuchPost => f.write_str("there is no such post"),
            DaemonError::OpenAndPrivate => {
                f.write_str("a private journal can't let anyone in; pick invite or approval")
            }
            DaemonError::BadLink(link) => write!(f, "this is not a journal link: {link}"),
            DaemonError::BadPeer(text) => write!(
                f,
                "not a peer: {text} (use NODE_ID, NODE_ID@IP:PORT, or IP:PORT with join)"
            ),
            DaemonError::BadNodeKeyFile => f.write_str("the node key file is damaged"),
            DaemonError::Network(why) => write!(f, "{why}"),
            DaemonError::BadProfile => f.write_str(
                "a display name needs a few letters, up to 64, on one line; a bio up to 500",
            ),
            DaemonError::BadSettings => f.write_str("could not save your settings"),
            DaemonError::NoIdentity => f.write_str("you have no identity in this journal"),
            DaemonError::NotAComment => f.write_str("you can quote only comments or this post"),
            DaemonError::Io(kind) => write!(f, "file error: {kind}"),
            DaemonError::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DaemonError {}

impl From<io::Error> for DaemonError {
    fn from(error: io::Error) -> Self {
        DaemonError::Io(error.kind())
    }
}

impl From<StoreError> for DaemonError {
    fn from(error: StoreError) -> Self {
        DaemonError::Store(error)
    }
}
