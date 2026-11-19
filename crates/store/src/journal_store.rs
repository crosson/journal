//! One journal's folder: placed, pending, and refused entries, plus bodies
//! (SPEC §13.7). Every change judges all entries again with `build_journal`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use journal_core::journal::{Bodies, Identities, JournalState, build_journal};
use journal_core::{Id, JournalError, SignedEnvelope};

use crate::body_store::BodyStore;
use crate::error::StoreError;
use crate::journal_file::JournalFile;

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
    /// No entry we know names this hash, so we don't keep it.
    Unwanted,
}

#[derive(Debug)]
pub struct JournalStore {
    id: Id,
    caps: Caps,
    journal_file: JournalFile,
    pending_file: JournalFile,
    refused_file: JournalFile,
    body_store: BodyStore,
    placed: Vec<SignedEnvelope>,
    waiting: Vec<SignedEnvelope>,
    refused: Vec<SignedEnvelope>,
    bodies: Bodies,
    state: JournalState,
}

const JOURNAL_FILE: &str = "journal.jrnl";
const PENDING_FILE: &str = "pending.jrnl";
const REFUSED_FILE: &str = "refused.jrnl";
const BODIES_DIR: &str = "bodies";

impl JournalStore {
    /// Start a new journal folder from its genesis entry and body. The
    /// genesis must check out, so its founder's identity log is needed.
    pub fn create(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        identities: &Identities,
    ) -> Result<JournalStore, StoreError> {
        let mut bodies = Bodies::new();
        bodies.insert(Id::hash_of(genesis_body), genesis_body.to_vec());
        let state = build_journal(
            &genesis.id,
            std::slice::from_ref(genesis),
            &bodies,
            identities,
        )
        .map_err(StoreError::Journal)?;
        fs::create_dir_all(dir)?;
        let mut journal_file = JournalFile::create(&dir.join(JOURNAL_FILE))?;
        let pending_file = JournalFile::create(&dir.join(PENDING_FILE))?;
        let refused_file = JournalFile::create(&dir.join(REFUSED_FILE))?;
        let body_store = BodyStore::open(&dir.join(BODIES_DIR))?;
        body_store.put(genesis_body)?;
        journal_file.append(genesis)?;
        Ok(JournalStore {
            id: genesis.id,
            caps: Caps::default(),
            journal_file,
            pending_file,
            refused_file,
            body_store,
            placed: vec![genesis.clone()],
            waiting: Vec::new(),
            refused: Vec::new(),
            bodies,
            state,
        })
    }

    /// Open a journal folder made by `create` and judge its entries.
    pub fn open(dir: &Path, id: &Id, identities: &Identities) -> Result<JournalStore, StoreError> {
        let journal = JournalFile::open(&dir.join(JOURNAL_FILE))?;
        let pending = JournalFile::open(&dir.join(PENDING_FILE))?;
        let refused = JournalFile::open(&dir.join(REFUSED_FILE))?;
        let body_store = BodyStore::open(&dir.join(BODIES_DIR))?;
        let all: Vec<SignedEnvelope> = journal
            .entries
            .iter()
            .chain(&pending.entries)
            .cloned()
            .collect();
        let bodies = load_bodies(&body_store, &all)?;
        let state = build_journal(id, &all, &bodies, identities).map_err(StoreError::Journal)?;
        let mut store = JournalStore {
            id: *id,
            caps: Caps::default(),
            journal_file: journal.file,
            pending_file: pending.file,
            refused_file: refused.file,
            body_store,
            placed: journal.entries,
            waiting: pending.entries,
            refused: refused.entries,
            bodies,
            state,
        };
        // Identity logs may have changed while we were closed.
        store.settle()?;
        Ok(store)
    }

    pub fn with_caps(mut self, caps: Caps) -> JournalStore {
        self.caps = caps;
        self
    }

    pub fn id(&self) -> Id {
        self.id
    }

    pub fn state(&self) -> &JournalState {
        &self.state
    }

    /// Entries in the journal file, in file order.
    pub fn placed(&self) -> &[SignedEnvelope] {
        &self.placed
    }

    /// Entries in the pending file, in file order.
    pub fn waiting(&self) -> &[SignedEnvelope] {
        &self.waiting
    }

    /// Entries in the refused log, oldest first.
    pub fn refused(&self) -> &[SignedEnvelope] {
        &self.refused
    }

    pub fn body(&self, hash: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        self.body_store.get(hash)
    }

    /// Take one entry for this journal, judge it, and file it.
    pub fn add_entry(
        &mut self,
        entry: &SignedEnvelope,
        identities: &Identities,
    ) -> Result<Verdict, StoreError> {
        if self.knows(&entry.id) {
            return Ok(Verdict::Known);
        }
        if entry.envelope.log != Some(self.id) {
            return Err(StoreError::WrongJournal);
        }
        self.waiting.push(entry.clone());
        self.judge(identities)?;
        let verdict = self.verdict_of(&entry.id);
        if verdict == Verdict::Waiting && self.is_orphan(&entry.id) && self.too_many_orphans() {
            // A waiting entry can't help place any other, so dropping it is safe.
            self.waiting.retain(|e| e.id != entry.id);
            self.state.not_placed.retain(|id| *id != entry.id);
            return Ok(Verdict::PendingFull);
        }
        if verdict == Verdict::Waiting {
            self.pending_file.append(entry)?;
        }
        self.settle()?;
        Ok(verdict)
    }

    /// Take a body. We keep it only if a known entry names its hash.
    pub fn add_body(
        &mut self,
        bytes: &[u8],
        identities: &Identities,
    ) -> Result<BodyVerdict, StoreError> {
        let hash = Id::hash_of(bytes);
        if self.bodies.contains_key(&hash) {
            return Ok(BodyVerdict::Known);
        }
        if !self.body_in_use(&hash) {
            return Ok(BodyVerdict::Unwanted);
        }
        self.body_store.put(bytes)?;
        self.bodies.insert(hash, bytes.to_vec());
        self.judge(identities)?;
        self.settle()?;
        Ok(BodyVerdict::Kept)
    }

    /// Judge again after identity logs change.
    pub fn recheck(&mut self, identities: &Identities) -> Result<(), StoreError> {
        self.judge(identities)?;
        self.settle()
    }

    /// Does an entry we keep name this body? A rejected entry may copy an
    /// honest entry's body hash; its rejection must not drop that body.
    fn body_in_use(&self, hash: &Id) -> bool {
        self.placed
            .iter()
            .chain(&self.waiting)
            .any(|e| e.envelope.body_hash == Some(*hash))
    }

    /// Waiting for a parent or an identity log. Entries waiting only for a
    /// body passed every check, so only members can make them; they don't
    /// count toward the cap (SPEC §13.7).
    fn is_orphan(&self, id: &Id) -> bool {
        self.state.missing_bodies.binary_search(id).is_err()
    }

    fn too_many_orphans(&self) -> bool {
        let orphans = self
            .waiting
            .iter()
            .filter(|e| self.is_orphan(&e.id))
            .count();
        orphans > self.caps.pending
    }

    fn knows(&self, id: &Id) -> bool {
        self.placed.iter().chain(&self.waiting).any(|e| e.id == *id)
    }

    fn judge(&mut self, identities: &Identities) -> Result<(), StoreError> {
        let all: Vec<SignedEnvelope> = self.placed.iter().chain(&self.waiting).cloned().collect();
        self.state =
            build_journal(&self.id, &all, &self.bodies, identities).map_err(StoreError::Journal)?;
        Ok(())
    }

    fn verdict_of(&self, id: &Id) -> Verdict {
        if self.state.accepted.contains_key(id) {
            return Verdict::Accepted;
        }
        if self.state.links.contains_key(id) {
            return Verdict::Void;
        }
        if let Some((_, error)) = self.state.rejected.iter().find(|(r, _)| r == id) {
            return Verdict::Refused(*error);
        }
        Verdict::Waiting
    }

    /// Move waiting entries that now have a verdict out of the pending file.
    fn settle(&mut self) -> Result<(), StoreError> {
        let mut still_waiting = Vec::new();
        let mut moved = false;
        for entry in std::mem::take(&mut self.waiting) {
            match self.verdict_of(&entry.id) {
                // A bad body is kept as proof: it can still be part of a fork.
                Verdict::Accepted | Verdict::Void | Verdict::Refused(JournalError::BadBody) => {
                    self.journal_file.append(&entry)?;
                    self.placed.push(entry);
                    moved = true;
                }
                Verdict::Refused(_) => {
                    self.refuse(entry)?;
                    moved = true;
                }
                _ => still_waiting.push(entry),
            }
        }
        self.waiting = still_waiting;
        if moved {
            self.pending_file.rewrite(&self.waiting)?;
        }
        Ok(())
    }

    /// Log a rejected entry, keeping only the newest, and drop its body.
    fn refuse(&mut self, entry: SignedEnvelope) -> Result<(), StoreError> {
        if let Some(hash) = entry.envelope.body_hash
            && !self.body_in_use(&hash)
        {
            self.body_store.remove(&hash)?;
            self.bodies.remove(&hash);
        }
        if self.refused.iter().any(|e| e.id == entry.id) {
            return Ok(());
        }
        self.refused.push(entry);
        if self.refused.len() > self.caps.refused {
            let extra = self.refused.len() - self.caps.refused;
            self.refused.drain(..extra);
            self.refused_file.rewrite(&self.refused)?;
        } else if let Some(last) = self.refused.last() {
            self.refused_file.append(last)?;
        }
        Ok(())
    }
}

/// Load every body we have for these entries. A damaged one is dropped, so
/// it counts as missing and sync can bring it again.
fn load_bodies(store: &BodyStore, entries: &[SignedEnvelope]) -> Result<Bodies, StoreError> {
    let hashes: BTreeSet<Id> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .collect();
    let mut bodies = Bodies::new();
    for hash in hashes {
        match store.get(&hash) {
            Ok(Some(bytes)) => {
                bodies.insert(hash, bytes);
            }
            Ok(None) => {}
            Err(StoreError::BodyDamaged(_) | StoreError::BodyTooLarge) => {
                store.remove(&hash)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(bodies)
}
