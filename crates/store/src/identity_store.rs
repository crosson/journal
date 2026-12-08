//! Identity logs on disk: one shared folder for every journal (SPEC §13.7).

use std::collections::{BTreeMap, BTreeSet};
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
    pub(crate) dir: PathBuf,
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
        Ok(self.add_many(std::slice::from_ref(entry))? == 1)
    }

    /// Save entries to their identities' logs, opening each log once.
    /// Returns how many were new.
    pub fn add_many(&self, entries: &[SignedEnvelope]) -> Result<usize, StoreError> {
        let mut by_log: BTreeMap<Id, Vec<&SignedEnvelope>> = BTreeMap::new();
        for entry in entries {
            let identity = log_of(entry).ok_or(StoreError::NotAnIdentityEntry)?;
            by_log.entry(identity).or_default().push(entry);
        }
        let mut added = 0;
        for (identity, list) in by_log {
            added += self.add_to_log(&identity, &list)?;
        }
        Ok(added)
    }

    fn add_to_log(&self, identity: &Id, list: &[&SignedEnvelope]) -> Result<usize, StoreError> {
        let path = self.path_for(identity);
        let (mut file, mut have) = if path.exists() {
            let opened = JournalFile::open(&path)?;
            let have: BTreeSet<Id> = opened.entries.iter().map(|e| e.id).collect();
            (opened.file, have)
        } else {
            (JournalFile::create(&path)?, BTreeSet::new())
        };
        let mut added = 0;
        for entry in list {
            if have.insert(entry.id) {
                file.append(entry)?;
                added += 1;
            }
        }
        Ok(added)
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

    pub(crate) fn path_for(&self, identity: &Id) -> PathBuf {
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
    // Lowercase only, as `path_for` writes it, so one ID has one file name.
    let lower = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(lower) {
        return None;
    }
    let mut bytes = Vec::new();
    for i in (0..hex.len()).step_by(2) {
        bytes.push(u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()?);
    }
    Id::from_bytes(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_must_be_hex() {
        let id = Id::hash_of(b"someone");
        let hex = id_to_hex(&id);
        assert_eq!(id_from_file_name(&format!("{hex}.jrnl")), Some(id));
        // A byte like `0a` written as `+a` must not read as the same ID.
        let at = (0..hex.len()).step_by(2).find(|&i| &hex[i..i + 1] == "0");
        let at = at.expect("some byte below 0x10");
        let plus = format!("{}+{}.jrnl", &hex[..at], &hex[at + 1..]);
        assert_eq!(id_from_file_name(&plus), None);
        let upper = format!("{}.jrnl", hex.to_ascii_uppercase());
        assert_eq!(id_from_file_name(&upper), None);
    }
}
