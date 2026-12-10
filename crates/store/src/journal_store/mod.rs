//! One journal's folder: placed, pending, and refused entries, plus bodies
//! (SPEC §13.7). A `JournalChecker` judges what is new; it checks
//! everything again only when it must.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use journal_core::journal::{
    Bodies, Identities, JournalChecker, JournalState, JournalView, MemberView, Viewer, Visibility,
    view_journal,
};
use journal_core::{Id, JournalError, SignedEnvelope};

use crate::body_store::BodyStore;
use crate::error::StoreError;
use crate::index::Index;
use crate::journal_file::JournalFile;
use crate::laps::Laps;
use crate::verdict::{Batch, BodyVerdict, Caps, Verdict};

use bodies::load_bodies;

mod bodies;
mod fork;
mod retry;
mod successor;

#[derive(Debug)]
pub struct JournalStore {
    id: Id,
    caps: Caps,
    journal_file: JournalFile,
    pending_file: JournalFile,
    refused_file: JournalFile,
    body_store: BodyStore,
    /// Our own pruned bodies: never served or indexed (SPEC §9.5).
    kept_store: BodyStore,
    /// The identities of whoever runs this client.
    owners: BTreeSet<Id>,
    placed: Vec<SignedEnvelope>,
    waiting: Vec<SignedEnvelope>,
    refused: Vec<SignedEnvelope>,
    bodies: Bodies,
    checker: JournalChecker,
    /// How many body-removing entries the last full body sweep saw.
    removers_seen: usize,
    /// How many full checks `settle` has looked after.
    full_checks_seen: u64,
    index: Index,
    /// The members as the index shows them, to spot who changed.
    members: Vec<MemberView>,
    /// Goes up each time something a reader can see changes.
    change_count: u64,
    /// Goes up each time a display name or bio comes or changes.
    profile_count: u64,
    /// `sync_items`, kept between calls. Emptied by `add_batch` when it
    /// brings something new, and by `recheck`: the only ways the entries
    /// change.
    sync_list: OnceLock<Arc<[(u64, Id)]>>,
}

const JOURNAL_FILE: &str = "journal.jrnl";
const PENDING_FILE: &str = "pending.jrnl";
const REFUSED_FILE: &str = "refused.jrnl";
const BODIES_DIR: &str = "bodies";
const KEPT_DIR: &str = "kept";
const INDEX_FILE: &str = "index.sqlite";

impl JournalStore {
    /// Start a new journal folder from its genesis entry and body. The
    /// genesis must check out, so its founder's identity log is needed.
    /// `owners` are the identities of whoever runs this client.
    pub fn create(
        dir: &Path,
        genesis: &SignedEnvelope,
        genesis_body: &[u8],
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let mut bodies = Bodies::new();
        bodies.insert(Id::hash_of(genesis_body), genesis_body.to_vec());
        let entries = std::slice::from_ref(genesis);
        JournalStore::create_from(dir, entries, bodies, identities, owners)
    }

    /// Start a new journal folder holding these entries, genesis first.
    /// Bodies no entry needs are dropped.
    pub(super) fn create_from(
        dir: &Path,
        entries: &[SignedEnvelope],
        bodies: Bodies,
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        let genesis = entries
            .first()
            .ok_or(StoreError::Journal(JournalError::NoGenesis))?;
        let checker = JournalChecker::new(&genesis.id, entries, &bodies, identities)
            .map_err(StoreError::Journal)?;
        fs::create_dir_all(dir)?;
        let mut journal_file = JournalFile::create(&dir.join(JOURNAL_FILE))?;
        let pending_file = JournalFile::create(&dir.join(PENDING_FILE))?;
        let refused_file = JournalFile::create(&dir.join(REFUSED_FILE))?;
        let body_store = BodyStore::open(&dir.join(BODIES_DIR))?;
        let kept_store = BodyStore::open(&dir.join(KEPT_DIR))?;
        for body in bodies.values() {
            body_store.put(body)?;
        }
        for entry in entries {
            journal_file.append(entry)?;
        }
        let index = Index::create(&dir.join(INDEX_FILE))?;
        let mut store = JournalStore {
            id: genesis.id,
            caps: Caps::default(),
            journal_file,
            pending_file,
            refused_file,
            body_store,
            kept_store,
            owners: owners.clone(),
            placed: entries.to_vec(),
            waiting: Vec::new(),
            refused: Vec::new(),
            bodies,
            checker,
            removers_seen: 0,
            full_checks_seen: 0,
            index,
            members: Vec::new(),
            change_count: 0,
            profile_count: 0,
            sync_list: OnceLock::new(),
        };
        if store.drop_removed_bodies(None)? {
            store.check_all(identities)?;
        }
        store.settle()?;
        store.refresh_index()?;
        store.change_count = 0;
        Ok(store)
    }

    /// Open a journal folder made by `create` and judge its entries.
    pub fn open(
        dir: &Path,
        id: &Id,
        identities: &Identities,
        owners: &BTreeSet<Id>,
    ) -> Result<JournalStore, StoreError> {
        JournalStore::open_timed(dir, id, identities, owners, &mut Laps::start())
    }

    /// Open, noting how long each part took in `laps`.
    pub fn open_timed(
        dir: &Path,
        id: &Id,
        identities: &Identities,
        owners: &BTreeSet<Id>,
        laps: &mut Laps,
    ) -> Result<JournalStore, StoreError> {
        let journal = JournalFile::open(&dir.join(JOURNAL_FILE))?;
        let pending = JournalFile::open(&dir.join(PENDING_FILE))?;
        let refused = JournalFile::open(&dir.join(REFUSED_FILE))?;
        let body_store = BodyStore::open(&dir.join(BODIES_DIR))?;
        let kept_store = BodyStore::open(&dir.join(KEPT_DIR))?;
        laps.lap("read entries");
        let mut all: Vec<SignedEnvelope> = journal
            .entries
            .iter()
            .chain(&pending.entries)
            .cloned()
            .collect();
        // An identity log may have grown since these were refused.
        let again = retry::only_refused(&refused.entries, &all);
        all.extend(again.iter().cloned());
        let bodies = load_bodies(&body_store, &all)?;
        laps.lap("read bodies");
        let checker =
            JournalChecker::new(id, &all, &bodies, identities).map_err(StoreError::Journal)?;
        laps.lap("check entries");
        let mut store = JournalStore {
            id: *id,
            caps: Caps::default(),
            journal_file: journal.file,
            pending_file: pending.file,
            refused_file: refused.file,
            body_store,
            kept_store,
            owners: owners.clone(),
            placed: journal.entries,
            waiting: pending.entries.into_iter().chain(again.clone()).collect(),
            refused: refused.entries,
            bodies,
            checker,
            removers_seen: 0,
            full_checks_seen: 0,
            index: Index::create(&dir.join(INDEX_FILE))?,
            members: Vec::new(),
            change_count: 0,
            profile_count: 0,
            sync_list: OnceLock::new(),
        };
        laps.lap("open index");
        if store.drop_removed_bodies(None)? {
            store.check_all(identities)?;
        }
        laps.lap("drop removed");
        store.settle_again(&again)?;
        laps.lap("settle");
        store.refresh_index()?;
        laps.lap("fill index");
        store.change_count = 0;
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
        self.checker.state()
    }

    /// The journal as it looks now, words included (even hidden ones).
    pub fn view(&self) -> JournalView {
        view_journal(self.checker.state(), &self.placed, &self.bodies)
    }

    /// Builds one post or comment at a time, words included (even hidden
    /// ones), without working out the whole view.
    pub fn viewer(&self) -> Viewer<'_> {
        Viewer::new(self.checker.state(), self.checker.entries(), &self.bodies)
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// A placed or waiting entry. Refused entries are forgotten by the
    /// checker, so they are never shared.
    pub fn envelope(&self, id: &Id) -> Option<&SignedEnvelope> {
        self.checker.entry(id)
    }

    /// Every placed and waiting entry, with its claimed time, for sync:
    /// sorted by time and then hash, with no repeats. Kept ready, since
    /// every sync session needs it and a big journal has many.
    pub fn sync_items(&self) -> Arc<[(u64, Id)]> {
        let list = self.sync_list.get_or_init(|| {
            let mut list: Vec<(u64, Id)> = self
                .placed
                .iter()
                .chain(&self.waiting)
                .map(|e| (e.envelope.ts, e.id))
                .collect();
            list.sort_unstable_by_key(sync_order);
            list.dedup_by_key(|item| sync_order(item));
            list.into()
        });
        Arc::clone(list)
    }

    /// The entries may change: build `sync_items` again when next asked.
    pub(super) fn forget_sync_list(&mut self) {
        self.sync_list.take();
    }

    /// Do we hold this body, ready to read?
    pub fn has_body(&self, hash: &Id) -> bool {
        self.bodies.contains_key(hash)
    }

    /// Private journals are shared only with members (SPEC §6.7). Only a
    /// fork can change this, so the genesis says it.
    pub fn is_private(&self) -> bool {
        self.checker.state().genesis_knobs.visibility == Visibility::Private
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

    /// One of our own bodies that an admin pruned. Never served to peers.
    pub fn kept_body(&self, hash: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        self.kept_store.get(hash)
    }

    /// Take one entry for this journal, judge it, and file it.
    pub fn add_entry(
        &mut self,
        entry: &SignedEnvelope,
        identities: &Identities,
    ) -> Result<Verdict, StoreError> {
        let batch = self.add_batch(std::slice::from_ref(entry), &[], identities)?;
        Ok(batch.entries.first().copied().unwrap_or(Verdict::Known))
    }

    /// Take a body. We keep it only if an entry we keep needs it.
    pub fn add_body(
        &mut self,
        bytes: &[u8],
        identities: &Identities,
    ) -> Result<BodyVerdict, StoreError> {
        let batch = self.add_batch(&[], std::slice::from_ref(&bytes.to_vec()), identities)?;
        Ok(batch.bodies.first().copied().unwrap_or(BodyVerdict::Known))
    }

    /// Take many entries and bodies at once and judge the journal only once,
    /// as sync delivers them. Verdicts come back in the same order.
    pub fn add_batch(
        &mut self,
        entries: &[SignedEnvelope],
        bodies: &[Vec<u8>],
        identities: &Identities,
    ) -> Result<Batch, StoreError> {
        let state = self.checker.state();
        let foreign =
            |e: &SignedEnvelope| e.envelope.log != Some(self.id) && !state.is_carried(&e.id);
        let wrong = entries.iter().any(|e| !self.knows(&e.id) && foreign(e));
        if wrong {
            return Err(StoreError::WrongJournal);
        }
        let mut new = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in entries {
            if !self.knows(&entry.id) && seen.insert(entry.id) {
                self.waiting.push(entry.clone());
                new.push(entry.id);
            }
        }
        if !new.is_empty() {
            self.forget_sync_list();
        }
        let mut body_verdicts = Vec::new();
        let mut new_bodies = Vec::new();
        for bytes in bodies {
            let (verdict, hash) = self.take_body(bytes, entries)?;
            if verdict == BodyVerdict::Kept {
                new_bodies.push(hash);
            }
            body_verdicts.push(verdict);
        }
        if new.is_empty() && new_bodies.is_empty() {
            return Ok(Batch {
                entries: vec![Verdict::Known; entries.len()],
                bodies: body_verdicts,
            });
        }
        // Judging may move or refuse entries. A batch of known entries
        // returned above, so it doesn't make the next sync build the list.
        self.forget_sync_list();
        let fresh: Vec<SignedEnvelope> = entries
            .iter()
            .filter(|e| new.contains(&e.id))
            .cloned()
            .collect();
        self.checker
            .add(&fresh, &new_bodies, &self.bodies, identities)
            .map_err(StoreError::Journal)?;
        let dropped_words = self.drop_removed_bodies(Some(&new))?;
        if dropped_words {
            self.check_all(identities)?;
        }
        let dropped = self.drop_extra_orphans(&new);
        let entry_verdicts = self.verdicts_for(entries, &new, &dropped);
        for entry in &self.waiting {
            if new.contains(&entry.id) && self.verdict_of(&entry.id) == Verdict::Waiting {
                self.pending_file.append(entry)?;
            }
        }
        self.settle()?;
        self.refresh_index()?;
        if dropped_words {
            self.index.forget_old_pages()?;
        }
        Ok(Batch {
            entries: entry_verdicts,
            bodies: body_verdicts,
        })
    }

    /// Save a body if an entry we keep, or one in this batch, needs it.
    /// The journal is judged later.
    fn take_body(
        &mut self,
        bytes: &[u8],
        batch: &[SignedEnvelope],
    ) -> Result<(BodyVerdict, Id), StoreError> {
        let hash = Id::hash_of(bytes);
        if self.bodies.contains_key(&hash) {
            return Ok((BodyVerdict::Known, hash));
        }
        let in_batch = batch.iter().any(|e| e.envelope.body_hash == Some(hash));
        if !in_batch && !self.body_wanted(&hash) {
            return Ok((BodyVerdict::Unwanted, hash));
        }
        self.body_store.put(bytes)?;
        self.bodies.insert(hash, bytes.to_vec());
        Ok((BodyVerdict::Kept, hash))
    }

    /// One verdict per entry given. A repeat within the batch is Known.
    fn verdicts_for(
        &self,
        entries: &[SignedEnvelope],
        new: &[Id],
        dropped: &BTreeSet<Id>,
    ) -> Vec<Verdict> {
        let mut seen = BTreeSet::new();
        entries
            .iter()
            .map(|entry| {
                if !new.contains(&entry.id) || !seen.insert(entry.id) {
                    Verdict::Known
                } else if dropped.contains(&entry.id) {
                    Verdict::PendingFull
                } else {
                    self.verdict_of(&entry.id)
                }
            })
            .collect()
    }

    /// Goes up each time something a reader can see changes, so the app
    /// knows when to look again. Starts at 0 when the journal opens.
    pub fn change_count(&self) -> u64 {
        self.change_count
    }

    /// Someone's display name or bio came or changed. Readers see names,
    /// so this counts as a change.
    pub fn profile_changed(&mut self) {
        self.change_count += 1;
        self.profile_count += 1;
    }

    /// Goes up only when a display name or bio comes or changes, so the
    /// app can keep names without reading every profile again.
    pub fn profile_count(&self) -> u64 {
        self.profile_count
    }

    /// Bring the index up to date, redoing only the rows that changed.
    fn refresh_index(&mut self) -> Result<(), StoreError> {
        let changes = self.checker.take_changes();
        let viewer = Viewer::new(self.checker.state(), self.checker.entries(), &self.bodies);
        let touched = viewer.touched(&changes, &self.members);
        self.index.update(&viewer, &touched)?;
        self.members = viewer.members();
        if !touched.is_empty() {
            self.change_count += 1;
        }
        Ok(())
    }

    /// Does an entry we keep name this body? A rejected entry may copy an
    /// honest entry's body hash; its rejection must not drop that body.
    fn body_in_use(&self, hash: &Id, leaving: &Id) -> bool {
        self.checker.named_by(hash).iter().any(|id| id != leaving)
    }

    /// Waiting for a parent or an identity log. Entries waiting only for a
    /// body passed every check, so only members can make them; they don't
    /// count toward the cap (SPEC §13.7).
    fn is_orphan(&self, id: &Id) -> bool {
        self.state().missing_bodies.binary_search(id).is_err()
    }

    /// If too many entries now wait for a parent or identity log, drop the
    /// newest new ones. A waiting entry can't help place any other, so
    /// dropping it is safe; sync brings it again later.
    fn drop_extra_orphans(&mut self, new: &[Id]) -> BTreeSet<Id> {
        let is_waiting_orphan =
            |store: &Self, id: &Id| store.verdict_of(id) == Verdict::Waiting && store.is_orphan(id);
        let mut orphans = self
            .waiting
            .iter()
            .filter(|e| is_waiting_orphan(self, &e.id))
            .count();
        let mut dropped = BTreeSet::new();
        for id in new.iter().rev() {
            if orphans <= self.caps.pending {
                break;
            }
            if is_waiting_orphan(self, id) {
                dropped.insert(*id);
                orphans -= 1;
            }
        }
        self.waiting.retain(|e| !dropped.contains(&e.id));
        self.checker.forget(&dropped);
        dropped
    }

    /// Do we hold this entry: placed, waiting, or just refused?
    pub fn knows(&self, id: &Id) -> bool {
        self.checker.knows(id)
    }

    /// Check everything again, e.g. after identity logs change or bodies
    /// were dropped, so the state matches what is on disk.
    fn check_all(&mut self, identities: &Identities) -> Result<(), StoreError> {
        self.checker
            .check_all(&self.bodies, identities)
            .map_err(StoreError::Journal)
    }

    fn verdict_of(&self, id: &Id) -> Verdict {
        let state = self.checker.state();
        if state.accepted.contains_key(id) {
            return Verdict::Accepted;
        }
        if state.links.contains_key(id) {
            return Verdict::Void;
        }
        if let Ok(at) = state.rejected.binary_search_by_key(id, |(r, _)| *r) {
            return Verdict::Refused(state.rejected[at].1);
        }
        Verdict::Waiting
    }

    /// Move waiting entries that now have a verdict out of the pending file.
    fn settle(&mut self) -> Result<(), StoreError> {
        self.move_unplaced_out()?;
        let mut still_waiting = Vec::new();
        let mut moved = false;
        let mut refused = BTreeSet::new();
        for entry in std::mem::take(&mut self.waiting) {
            match self.verdict_of(&entry.id) {
                // A bad body is kept as proof: it can still be part of a fork.
                Verdict::Accepted | Verdict::Void | Verdict::Refused(JournalError::BadBody) => {
                    self.journal_file.append(&entry)?;
                    self.placed.push(entry);
                    moved = true;
                }
                Verdict::Refused(_) => {
                    refused.insert(entry.id);
                    self.refuse(entry)?;
                    moved = true;
                }
                _ => still_waiting.push(entry),
            }
        }
        self.waiting = still_waiting;
        self.checker.forget(&refused);
        if moved {
            self.pending_file.rewrite(&self.waiting)?;
        }
        Ok(())
    }

    /// A full check can change the verdict of an entry already in the
    /// journal file: say a late revoke voids a post, so a comment on it is
    /// now refused, and anything built on that comment waits. The journal
    /// file holds only placed entries (SPEC §13.7), so these move out:
    /// refused ones to the refused log, waiting ones back to pending.
    fn move_unplaced_out(&mut self) -> Result<(), StoreError> {
        let checks = self.checker.full_checks();
        if checks == self.full_checks_seen {
            return Ok(());
        }
        self.full_checks_seen = checks;
        let still_placed = |store: &Self, id: &Id| {
            matches!(
                store.verdict_of(id),
                Verdict::Accepted | Verdict::Void | Verdict::Refused(JournalError::BadBody)
            )
        };
        let out: Vec<SignedEnvelope> = self
            .placed
            .iter()
            .filter(|e| !still_placed(self, &e.id))
            .cloned()
            .collect();
        if out.is_empty() {
            return Ok(());
        }
        let moving: BTreeSet<Id> = out.iter().map(|e| e.id).collect();
        self.placed.retain(|e| !moving.contains(&e.id));
        self.journal_file.rewrite(&self.placed)?;
        let mut refused = BTreeSet::new();
        for entry in out {
            if self.verdict_of(&entry.id) == Verdict::Waiting {
                self.pending_file.append(&entry)?;
                self.waiting.push(entry);
            } else {
                refused.insert(entry.id);
                self.refuse(entry)?;
            }
        }
        self.checker.forget(&refused);
        Ok(())
    }

    /// Log a rejected entry, keeping only the newest, and drop its body.
    fn refuse(&mut self, entry: SignedEnvelope) -> Result<(), StoreError> {
        if let Some(hash) = entry.envelope.body_hash
            && !self.body_in_use(&hash, &entry.id)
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

/// Sync's order: claimed time, then the hash part of the ID, as
/// Negentropy compares them.
fn sync_order(item: &(u64, Id)) -> (u64, [u8; 32]) {
    (item.0, *item.1.digest())
}
