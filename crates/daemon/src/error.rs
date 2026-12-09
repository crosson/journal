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
    /// No live device of yours has that cert.
    NoSuchDevice,
    /// Turning off the computer you use is "I lost this device" instead.
    CantTurnOffThisDevice,
    /// The browser's key has no live `web` cert here (SPEC §4.4).
    NotPaired,
    /// This site lacks the browser's last entry, so it is behind.
    SiteBehind,
    /// The site's chain for this key doesn't end where the browser's does.
    OutOfStep,
    /// Something a browser may not write here, or not yet.
    NotForWeb,
    NoSuchPost,
    NoSuchEntry,
    /// Only the author may edit or delete.
    NotYourEntry,
    /// Signing up on the web needs a journal anyone may join, for now.
    NeedsInvite,
    /// Importing an identity needs a home with none yet.
    HasIdentities,
    /// Someone picked who isn't a member here.
    NotAMember,
    NoInviteInLink,
    /// A private journal, which only members may read.
    PrivateJournal,
    NoSuchInvite,
    /// You already have this journal here.
    AlreadyHere,
    /// Joining a fork needs the journal it came from, with this ID.
    NeedParent(String),
    /// Taking in an export is for journals you are in; join first.
    JoinFirst,
    NoGenesisInExport,
    ManyJournalsInExport,
    /// A folder that is not empty and not an old export.
    NotAnExport(String),
    /// An older invite link, without the invite entry a network join needs.
    NoEntryInLink,
    NoPeersInLink,
    /// Open admission with private visibility.
    OpenAndPrivate,
    /// Not a journal link.
    BadLink(String),
    /// A pair code that can't be read, and why.
    BadPairCode(&'static str),
    /// A peer typed wrong.
    BadPeer(String),
    TooManyBlocked,
    BadBlockedFile,
    BadNetLimits,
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
    /// A change that changes nothing.
    NothingToChange,
    NoSuchTopic,
    /// A pasted proposal or approval that can't be read.
    BadBlock,
    /// A new volume would need more snapshot parts than allowed.
    TooMuchToCarry,
    /// That journal doesn't continue this one.
    NotASuccessor,
    /// An approval, or a proposal, for some other action or journal.
    NotThisProposal,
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
            DaemonError::NoSuchDevice => {
                f.write_str("that device isn't one of yours, or it's already off")
            }
            DaemonError::CantTurnOffThisDevice => {
                f.write_str("you can't turn off the computer you're using")
            }
            DaemonError::NotPaired => {
                f.write_str("this browser isn't paired here, or its pairing ran out")
            }
            DaemonError::SiteBehind => f.write_str("this site is behind; please try again later"),
            DaemonError::OutOfStep => f.write_str(
                "this browser's key is out of step with the site; start over with a new key",
            ),
            DaemonError::NotForWeb => f.write_str("a browser can't write that here"),
            DaemonError::NoSuchPost => f.write_str("there is no such post"),
            DaemonError::NoSuchEntry => f.write_str("there is no such post or comment"),
            DaemonError::HasIdentities => f.write_str(
                "this app has an identity already; importing one needs a new data folder",
            ),
            DaemonError::NeedsInvite => f.write_str("this journal needs an invite to join"),
            DaemonError::NotYourEntry => {
                f.write_str("you can only change your own posts and comments")
            }
            DaemonError::NotAMember => f.write_str("that person isn't a member here"),
            DaemonError::NoInviteInLink => f.write_str("this link has no invite in it"),
            DaemonError::PrivateJournal => f.write_str("it is private; only members can read it"),
            DaemonError::NoSuchInvite => {
                f.write_str("the journal has no invite matching this link")
            }
            DaemonError::AlreadyHere => f.write_str("you already have this journal"),
            DaemonError::NeedParent(id) => write!(
                f,
                "this is a fork; you need the journal it came from first ({id})"
            ),
            DaemonError::JoinFirst => f.write_str("you are not in this journal; join it first"),
            DaemonError::NoGenesisInExport => {
                f.write_str("the export is missing the journal's start")
            }
            DaemonError::ManyJournalsInExport => {
                f.write_str("the export holds more than one journal")
            }
            DaemonError::NotAnExport(dir) => {
                write!(
                    f,
                    "{dir} already has other files in it; pick an empty folder"
                )
            }
            DaemonError::NoEntryInLink => {
                f.write_str("this link is too old to join over the network; ask for a new one")
            }
            DaemonError::NoPeersInLink => f.write_str("this link names no peers to join from"),
            DaemonError::OpenAndPrivate => {
                f.write_str("a private journal can't let anyone in; pick invite or approval")
            }
            DaemonError::BadLink(link) => write!(f, "this is not a journal link: {link}"),
            DaemonError::BadPairCode(why) => write!(f, "this pair code won't work: {why}"),
            DaemonError::BadPeer(text) => write!(
                f,
                "not a peer: {text} (use NODE_ID, NODE_ID@IP:PORT, or IP:PORT with join)"
            ),
            DaemonError::TooManyBlocked => write!(
                f,
                "you can block at most {} nodes",
                crate::blocked_nodes::MAX_BLOCKED
            ),
            DaemonError::BadBlockedFile => {
                f.write_str("the blocked nodes file is damaged; fix or delete it")
            }
            DaemonError::BadNetLimits => f.write_str(
                "sessions in all: 16 to 4096; from one node: 4 up to that; nodes remembered: 256 to 1000000",
            ),
            DaemonError::BadNodeKeyFile => f.write_str("the node key file is damaged"),
            DaemonError::Network(why) => write!(f, "{why}"),
            DaemonError::BadProfile => f.write_str(
                "a display name needs a few letters, up to 64, on one line; a bio up to 500",
            ),
            DaemonError::BadSettings => f.write_str("could not save your settings"),
            DaemonError::NoIdentity => f.write_str("you have no identity in this journal"),
            DaemonError::NotAComment => f.write_str("you can quote only comments or this post"),
            DaemonError::NothingToChange => f.write_str("nothing changed"),
            DaemonError::NoSuchTopic => f.write_str("there is no such topic"),
            DaemonError::TooMuchToCarry => {
                f.write_str("that is too much to carry; carry fewer months")
            }
            DaemonError::NotASuccessor => {
                f.write_str("that journal is not a successor of this one")
            }
            DaemonError::BadBlock => {
                f.write_str("that block can't be read; copy all of it and try again")
            }
            DaemonError::NotThisProposal => {
                f.write_str("that is for some other proposal or journal")
            }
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

impl From<crate::node::NodeError> for DaemonError {
    fn from(error: crate::node::NodeError) -> Self {
        DaemonError::Network(error.to_string())
    }
}

impl From<StoreError> for DaemonError {
    fn from(error: StoreError) -> Self {
        DaemonError::Store(error)
    }
}
