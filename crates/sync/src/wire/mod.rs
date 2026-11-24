//! The messages peers send each other (SPEC §14.11). Each is a 4-byte
//! length, then one canonical CBOR map. Every list has a cap.

use journal_core::{Id, PublicKey, Signature};

mod caps;
mod decode;
mod encode;
mod error;

pub use decode::{decode_message, frame_len};
pub use encode::encode_frame;
pub use error::WireError;

/// Protocol versions this build speaks.
pub const VERSIONS: [u64; 1] = [1];

/// Largest message, length prefix not counted.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// Most IDs in one `WANT`, `GONE`, or `ANNOUNCE`.
pub const MAX_IDS: usize = 1024;
/// Most entries or bodies in one `ENTRIES`, `BODIES`, or `LOG`.
pub const MAX_ITEMS: usize = 1024;
/// Most identity logs asked for at once.
pub const MAX_LOGS: usize = 256;
/// Most log heads in one `LOG_HEADS`.
pub const MAX_HEADS: usize = 1024;
/// Most peers shared in one `PEERS`.
pub const MAX_PEERS: usize = 64;
/// Most versions one `HELLO` may list.
pub const MAX_VERSIONS: usize = 16;
/// Largest Negentropy message.
pub const MAX_RECONCILE_BYTES: usize = 512 * 1024;
/// An iroh node ID is an Ed25519 public key.
pub const NODE_ID_LEN: usize = 32;
/// Login nonces (SPEC §14.7).
pub const NONCE_LEN: usize = 32;

/// Which half of an entry a `WANT` asks for (SPEC §14.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Envelope,
    Body,
}

/// One message. All but `Hello` and `Bye` belong to one journal's stream,
/// which starts with `Subscribe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Hello {
        versions: Vec<u64>,
    },
    Bye,
    Subscribe {
        journal: Id,
    },
    Subscribed,
    /// We don't have that journal, or won't share it.
    NoJournal,
    Unsubscribe,
    /// One Negentropy round over envelope IDs (SPEC §14.4).
    Reconcile {
        data: Vec<u8>,
    },
    Want {
        part: Part,
        ids: Vec<Id>,
    },
    /// Signed envelopes, as bytes; the receiver opens and checks each.
    Entries {
        envelopes: Vec<Vec<u8>>,
    },
    Bodies {
        bodies: Vec<Vec<u8>>,
    },
    /// These were deleted or pruned; their bodies won't come (SPEC §14.6).
    Gone {
        ids: Vec<Id>,
    },
    WantLog {
        identities: Vec<Id>,
    },
    /// One identity log, answering `WantLog`: one per identity asked. Also
    /// the body of its latest profile, if we hold it (SPEC §14.4).
    Log {
        identity: Id,
        entries: Vec<Vec<u8>>,
        profile: Option<Vec<u8>>,
    },
    /// The last entry of each member's log we hold, so the other side can
    /// ask for logs that grew (SPEC §14.4).
    LogHeads {
        heads: Vec<LogHead>,
    },
    /// New entries, sent live (SPEC §14.4).
    Announce {
        ids: Vec<Id>,
    },
    /// Other peers for this journal, by iroh node ID.
    Peers {
        nodes: Vec<[u8; NODE_ID_LEN]>,
    },
    /// A body that matches its hash but breaks the rules (SPEC §9.7).
    Proof {
        envelope: Vec<u8>,
        body: Vec<u8>,
    },
    /// Nothing more to ask, and all we have was offered. A one-shot sync
    /// ends when both sides have said it.
    Done,
    /// Prove you are a member of this private journal (SPEC §14.7).
    Challenge {
        nonce: [u8; NONCE_LEN],
    },
    /// A login answer: our nonce, the device that signed, the signature,
    /// who we are, our whole identity log, and maybe our own new admit.
    Auth {
        nonce: [u8; NONCE_LEN],
        device: PublicKey,
        sig: Signature,
        identity: Id,
        log: Vec<Vec<u8>>,
        admit: Option<Vec<u8>>,
    },
}

/// One line of `LogHeads`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogHead {
    pub identity: Id,
    /// The log's last entry.
    pub head: Id,
    /// We hold the body of the log's latest profile.
    pub profile: bool,
}

/// Message kinds on the wire. Never reuse a number.
pub(crate) mod kind {
    pub const HELLO: u64 = 0;
    pub const BYE: u64 = 1;
    pub const SUBSCRIBE: u64 = 2;
    pub const SUBSCRIBED: u64 = 3;
    pub const NO_JOURNAL: u64 = 4;
    pub const UNSUBSCRIBE: u64 = 5;
    pub const RECONCILE: u64 = 6;
    pub const WANT: u64 = 7;
    pub const ENTRIES: u64 = 8;
    pub const BODIES: u64 = 9;
    pub const GONE: u64 = 10;
    pub const WANT_LOG: u64 = 11;
    pub const LOG: u64 = 12;
    pub const ANNOUNCE: u64 = 13;
    pub const PEERS: u64 = 14;
    pub const PROOF: u64 = 15;
    pub const CHALLENGE: u64 = 16;
    pub const AUTH: u64 = 17;
    pub const DONE: u64 = 18;
    pub const LOG_HEADS: u64 = 19;
}

/// Map keys inside a message. Key 0 is always the kind.
pub(crate) mod key {
    pub const KIND: u64 = 0;
    pub const A: u64 = 1;
    pub const B: u64 = 2;
    pub const C: u64 = 3;
    pub const D: u64 = 4;
    pub const E: u64 = 5;
    pub const F: u64 = 6;
}
