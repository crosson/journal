//! Identity logs on disk: one shared folder for every journal (SPEC §13.7).

use std::fs;
use std::path::{Path, PathBuf};

use journal_core::identity::build_identity;
use journal_core::journal::Identities;
use journal_core::{Id, SignedEnvelope};

use crate::error::StoreError;
use crate::hex::id_to_hex;
use crate::journal_file::JournalFile;

/// A folder with one log file per identity.
#[derive(Debug)]
pub struct IdentityStore {
    dir: PathBuf,
}

impl IdentityStore {
    /// Use this folder, making it if needed.
    pub fn open(dir: &Path) -> Result<IdentityStore, StoreError> {
        fs::create_dir_all(dir)?;
        Ok(IdentityStore {
            dir: dir.to_path_buf(),
        })
    }

    /// Every entry we have for this identity, in file order. Empty if none.
    pub fn entries(&self, identity: &Id) -> Result<Vec<SignedEnvelope>, StoreError> {
        let path = self.path_for(identity);
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(JournalFile::open(&path)?.entries)
    }

    /// Save one entry to its identity's log. Returns false if we had it already.
    pub fn add(&self, entry: &SignedEnvelope) -> Result<bool, StoreError> {
        let identity = log_of(entry).ok_or(StoreError::NotAnIdentityEntry)?;
        let path = self.path_for(&identity);
        let mut file = if path.exists() {
            let opened = JournalFile::open(&path)?;
            if opened.entries.iter().any(|e| e.id == entry.id) {
                return Ok(false);
            }
            opened.file
        } else {
            JournalFile::create(&path)?
        };
        file.append(entry)?;
        Ok(true)
    }

    /// Every identity we hold a log for.
    pub fn identities(&self) -> Result<Vec<Id>, StoreError> {
        let mut found = Vec::new();
        for item in fs::read_dir(&self.dir)? {
            let name = item?.file_name();
            if let Some(id) = name.to_str().and_then(id_from_file_name) {
                found.push(id);
            }
        }
        found.sort();
        Ok(found)
    }

    /// Every identity log we hold, read and checked. Logs with no inception
    /// yet are left out: entries by those people wait.
    pub fn load_all(&self) -> Result<Identities, StoreError> {
        let mut states = Identities::new();
        for identity in self.identities()? {
            if let Ok(state) = build_identity(&identity, &self.entries(&identity)?) {
                states.insert(identity, state);
            }
        }
        Ok(states)
    }

    fn path_for(&self, identity: &Id) -> PathBuf {
        self.dir.join(format!("{}.jrnl", id_to_hex(identity)))
    }
}

/// Which identity's log an entry goes in. An inception starts its own log.
fn log_of(entry: &SignedEnvelope) -> Option<Id> {
    if !entry.envelope.entry_type.starts_with("id.") {
        return None;
    }
    Some(entry.envelope.log.unwrap_or(entry.id))
}

fn id_from_file_name(name: &str) -> Option<Id> {
    let hex = name.strip_suffix(".jrnl")?;
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut bytes = Vec::new();
    for i in (0..hex.len()).step_by(2) {
        bytes.push(u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()?);
    }
    Id::from_bytes(&bytes).ok()
}
