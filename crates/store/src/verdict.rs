use journal_core::JournalError;

/// How many orphans the pending file may hold, and how many entries the
/// refused log keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub pending: usize,
    pub refused: usize,
}

impl Default for Caps {
    fn default() -> Self {
        Caps {
            pending: 10_000,
            refused: 1_000,
        }
    }
}

/// What happened to one entry we were given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    /// Kept as a link in the history, with no effect (SPEC §9.4).
    Void,
    /// No verdict yet: it waits in the pending file.
    Waiting,
    Refused(JournalError),
    /// It would wait, but the pending file is full. Sync will bring it again.
    PendingFull,
    /// We had it already.
    Known,
}

/// What happened to one body we were given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyVerdict {
    Kept,
    /// We had it already.
    Known,
    /// No entry we keep needs this body: none names its hash, or every one
    /// that does was deleted or pruned.
    Unwanted,
}

/// What happened to a batch: one verdict per entry and per body, in the
/// order they were given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub entries: Vec<Verdict>,
    pub bodies: Vec<BodyVerdict>,
}
