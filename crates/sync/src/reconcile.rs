//! Working out which envelopes two peers lack, with Negentropy (SPEC §14.4).
//! Items are sorted by claimed time only to split ranges well; claimed
//! times never affect validity.

use std::collections::BTreeSet;

use journal_core::Id;
use journal_core::registry::HASH_BLAKE3;
use negentropy::{Negentropy, NegentropyStorageVector};

use crate::wire::MAX_RECONCILE_BYTES;

/// Most rounds one reconciliation may take before we give up on the peer.
pub const MAX_ROUNDS: usize = 64;

/// Our own messages stay well under the wire cap.
const FRAME_LIMIT: u64 = (MAX_RECONCILE_BYTES / 2) as u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconcileError {
    /// The peer's message made no sense.
    Garbled,
    TooManyRounds,
    /// The peer named an ID we can't read; a bug or a newer protocol.
    BadId,
}

impl std::fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            ReconcileError::Garbled => "the peer's reconcile message makes no sense",
            ReconcileError::TooManyRounds => "reconciling took too many rounds",
            ReconcileError::BadId => "the peer named an ID we can't read",
        };
        write!(f, "{text}")
    }
}

impl std::error::Error for ReconcileError {}

/// What the initiator does after a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Send this to the peer and wait for its reply.
    Send(Vec<u8>),
    Done,
}

/// The envelope IDs one side holds, each with its claimed time.
fn storage(items: &[(u64, Id)]) -> Result<NegentropyStorageVector, ReconcileError> {
    let items: BTreeSet<&(u64, Id)> = items.iter().collect();
    let mut storage = NegentropyStorageVector::with_capacity(items.len());
    for (time, id) in items {
        let digest = negentropy::Id::from_byte_array(*id.digest());
        storage
            .insert(*time, digest)
            .map_err(|_| ReconcileError::Garbled)?;
    }
    storage.seal().map_err(|_| ReconcileError::Garbled)?;
    Ok(storage)
}

fn to_id(digest: &negentropy::Id) -> Result<Id, ReconcileError> {
    let mut bytes = vec![HASH_BLAKE3];
    bytes.extend_from_slice(digest.as_bytes());
    Id::from_bytes(&bytes).map_err(|_| ReconcileError::BadId)
}

/// The side that starts. It learns both what it needs and what only it has.
pub struct Initiator {
    negentropy: Negentropy<'static, NegentropyStorageVector>,
    rounds: usize,
    need: Vec<negentropy::Id>,
    have: Vec<negentropy::Id>,
}

impl Initiator {
    /// Start, and get the first message to send.
    pub fn start(items: &[(u64, Id)]) -> Result<(Initiator, Vec<u8>), ReconcileError> {
        let mut negentropy =
            Negentropy::owned(storage(items)?, FRAME_LIMIT).map_err(|_| ReconcileError::Garbled)?;
        let first = negentropy.initiate().map_err(|_| ReconcileError::Garbled)?;
        let initiator = Initiator {
            negentropy,
            rounds: 1,
            need: Vec::new(),
            have: Vec::new(),
        };
        Ok((initiator, first))
    }

    /// Take the peer's reply.
    pub fn step(&mut self, reply: &[u8]) -> Result<Step, ReconcileError> {
        if self.rounds >= MAX_ROUNDS {
            return Err(ReconcileError::TooManyRounds);
        }
        self.rounds += 1;
        let next = self
            .negentropy
            .reconcile_with_ids(reply, &mut self.have, &mut self.need)
            .map_err(|_| ReconcileError::Garbled)?;
        Ok(next.map_or(Step::Done, Step::Send))
    }

    /// Envelopes the peer has and we lack.
    pub fn need(&self) -> Result<Vec<Id>, ReconcileError> {
        self.need.iter().map(to_id).collect()
    }

    /// Envelopes we have and the peer lacks.
    pub fn have(&self) -> Result<Vec<Id>, ReconcileError> {
        self.have.iter().map(to_id).collect()
    }
}

/// The side that answers.
pub struct Responder {
    negentropy: Negentropy<'static, NegentropyStorageVector>,
    rounds: usize,
}

impl Responder {
    pub fn new(items: &[(u64, Id)]) -> Result<Responder, ReconcileError> {
        let negentropy =
            Negentropy::owned(storage(items)?, FRAME_LIMIT).map_err(|_| ReconcileError::Garbled)?;
        Ok(Responder {
            negentropy,
            rounds: 0,
        })
    }

    /// Answer one message from the initiator.
    pub fn answer(&mut self, query: &[u8]) -> Result<Vec<u8>, ReconcileError> {
        if self.rounds >= MAX_ROUNDS {
            return Err(ReconcileError::TooManyRounds);
        }
        self.rounds += 1;
        self.negentropy
            .reconcile(query)
            .map_err(|_| ReconcileError::Garbled)
    }
}
