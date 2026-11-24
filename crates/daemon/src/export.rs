//! Exports: a journal in a folder, for USB sticks (SPEC §13.7).
//!
//! ```text
//! DIR/journal.jrnl   placed entries, without bad-body proofs
//! DIR/identities/    the identity logs those entries need, and each
//!                    one's latest profile body
//! DIR/bodies/        bodies we hold (never kept/ or removed ones)
//! ```

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use journal_core::journal::{JournalFacts, read_journal_facts};
use journal_core::limits::MAX_PROFILE_BODY_BYTES;
use journal_core::{Id, SignedEnvelope};
use journal_store::{BodyStore, IdentityStore, JournalFile, StoreError};

use crate::Home;
use crate::error::DaemonError;
use crate::hex::id_to_hex;
use crate::journals::OpenJournal;

const JOURNAL_FILE: &str = "journal.jrnl";
const IDENTITIES_DIR: &str = "identities";
const BODIES_DIR: &str = "bodies";

/// The most entries we take from one identity log in an export. Honest
/// logs are tiny; this stops one export from filling the disk.
const MAX_LOG_ENTRIES: usize = 1_000;

/// What an export holds, already read and checked.
pub struct Export {
    pub journal: Id,
    pub entries: Vec<SignedEnvelope>,
    pub bodies: Vec<Vec<u8>>,
    pub identity_entries: Vec<SignedEnvelope>,
    /// Profile bodies, by identity: unchecked until the store takes them.
    pub profiles: Vec<(Id, Vec<u8>)>,
}

/// Write the journal to `dir`. An old export there is replaced; any other
/// folder that already exists is left alone.
pub fn export(home: &Home, open: &OpenJournal, dir: &Path) -> Result<usize, DaemonError> {
    clear_old_export(dir)?;
    let state = open.store.state();
    let bad_bodies: BTreeSet<Id> = state.rejected.iter().map(|(id, _)| *id).collect();
    let entries: Vec<&SignedEnvelope> = open
        .store
        .placed()
        .iter()
        .filter(|e| !bad_bodies.contains(&e.id))
        .collect();

    let mut file = JournalFile::create(&dir.join(JOURNAL_FILE))?;
    let bodies = BodyStore::open(&dir.join(BODIES_DIR))?;
    for entry in &entries {
        file.append(entry)?;
        if let Some(bytes) = entry
            .envelope
            .body_hash
            .and_then(|h| open.store.body(&h).ok().flatten())
        {
            bodies.put(&bytes)?;
        }
    }
    let mine = IdentityStore::open(&home.identities_dir())?;
    let theirs = IdentityStore::open(&dir.join(IDENTITIES_DIR))?;
    for identity in needed_identities(open.store.id(), &entries) {
        for entry in mine.entries(&identity)? {
            theirs.add(&entry)?;
        }
        if let Some(body) = mine.profile_body(&identity)? {
            theirs.add_profile(&identity, &body)?;
        }
    }
    Ok(entries.len())
}

/// Read an export for `journal`, or for the only journal in it if None.
/// Everything is untrusted: entries are opened and checked as they are
/// read, bodies are checked against their hash, and only what this
/// journal's entries need is taken.
pub fn read_export(dir: &Path, journal: Option<Id>) -> Result<Export, DaemonError> {
    let all = JournalFile::read(&dir.join(JOURNAL_FILE))?;
    let journal = match journal {
        Some(id) => id,
        None => only_genesis(&all)?,
    };
    let entries: Vec<SignedEnvelope> = all
        .into_iter()
        .filter(|e| e.id == journal || e.envelope.log == Some(journal))
        .collect();
    if !entries.iter().any(|e| e.id == journal) {
        return Err(DaemonError::NoGenesisInExport);
    }
    let refs: Vec<&SignedEnvelope> = entries.iter().collect();
    let needed = needed_identities(journal, &refs);
    let identity_entries = read_identity_logs(dir, &needed)?;
    let profiles = read_profiles(dir, &needed)?;
    let bodies = read_bodies(dir, &entries)?;
    Ok(Export {
        journal,
        entries,
        bodies,
        identity_entries,
        profiles,
    })
}

/// Authors of these entries, plus the genesis admins.
fn needed_identities(journal: Id, entries: &[&SignedEnvelope]) -> BTreeSet<Id> {
    let mut needed: BTreeSet<Id> = entries.iter().filter_map(|e| e.envelope.author).collect();
    let genesis = entries.iter().find(|e| e.id == journal);
    if let Some(Ok(JournalFacts::Genesis { admins, .. })) =
        genesis.map(|g| read_journal_facts(&g.envelope))
    {
        needed.extend(admins);
    }
    needed
}

/// The one genesis in the file, if there is exactly one.
fn only_genesis(entries: &[SignedEnvelope]) -> Result<Id, DaemonError> {
    let geneses: Vec<Id> = entries
        .iter()
        .filter(|e| e.envelope.log.is_none() && e.envelope.entry_type == "journal.genesis")
        .map(|e| e.id)
        .collect();
    match geneses.as_slice() {
        [one] => Ok(*one),
        [] => Err(DaemonError::NoGenesisInExport),
        _ => Err(DaemonError::ManyJournalsInExport),
    }
}

fn read_identity_logs(
    dir: &Path,
    needed: &BTreeSet<Id>,
) -> Result<Vec<SignedEnvelope>, DaemonError> {
    let mut found = Vec::new();
    for identity in needed {
        let path = dir
            .join(IDENTITIES_DIR)
            .join(format!("{}.jrnl", id_to_hex(identity)));
        if !path.exists() {
            continue;
        }
        let log: Vec<SignedEnvelope> = JournalFile::read(&path)?
            .into_iter()
            .filter(|e| e.envelope.entry_type.starts_with("id."))
            .filter(|e| e.id == *identity || e.envelope.log == Some(*identity))
            .take(MAX_LOG_ENTRIES)
            .collect();
        found.extend(log);
    }
    Ok(found)
}

/// Profile bodies next to the logs, as raw bytes. Too big ones are
/// skipped; the identity store checks the rest when it takes them.
fn read_profiles(dir: &Path, needed: &BTreeSet<Id>) -> Result<Vec<(Id, Vec<u8>)>, DaemonError> {
    let mut found = Vec::new();
    for identity in needed {
        let path = dir
            .join(IDENTITIES_DIR)
            .join(format!("{}.profile", id_to_hex(identity)));
        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let limit = u64::try_from(MAX_PROFILE_BODY_BYTES).unwrap_or(u64::MAX);
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() <= MAX_PROFILE_BODY_BYTES {
            found.push((*identity, bytes));
        }
    }
    Ok(found)
}

/// Bodies the entries name. Damaged or swapped ones are skipped.
fn read_bodies(dir: &Path, entries: &[SignedEnvelope]) -> Result<Vec<Vec<u8>>, DaemonError> {
    let folder = dir.join(BODIES_DIR);
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let store = BodyStore::open(&folder)?;
    let hashes: BTreeSet<Id> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash)
        .collect();
    let mut bodies = Vec::new();
    for hash in hashes {
        match store.get(&hash) {
            Ok(Some(bytes)) => bodies.push(bytes),
            Ok(None) | Err(StoreError::BodyDamaged(_) | StoreError::BodyTooLarge) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(bodies)
}

/// Make `dir` ready for a new export. Only an old export is cleared; an
/// empty folder is fine; anything else is left alone.
fn clear_old_export(dir: &Path) -> Result<(), DaemonError> {
    if !dir.exists() {
        fs::create_dir_all(dir)?;
        return Ok(());
    }
    if fs::read_dir(dir)?.next().is_none() {
        return Ok(());
    }
    if !dir.join(JOURNAL_FILE).is_file() {
        return Err(DaemonError::NotAnExport(dir.display().to_string()));
    }
    fs::remove_file(dir.join(JOURNAL_FILE))?;
    for sub in [IDENTITIES_DIR, BODIES_DIR] {
        if dir.join(sub).is_dir() {
            fs::remove_dir_all(dir.join(sub))?;
        }
    }
    Ok(())
}
