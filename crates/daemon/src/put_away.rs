//! Journals put away on this computer (SPEC §12.2): off the list and not
//! synced, but kept on disk. Local only; no peer hears about it.
//!
//! The list is a small file in the home: one journal ID (hex) per line.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use journal_core::Id;

use crate::error::DaemonError;
use crate::hex::{id_from_hex, id_to_hex};
use crate::home::Home;
use crate::journals::{self, JournalInfo};

const FILE: &str = "put-away";

fn path(home: &Home) -> PathBuf {
    home.dir().join(FILE)
}

/// The journals you put away. Lines that aren't an ID are skipped.
pub fn ids(home: &Home) -> Result<BTreeSet<Id>, DaemonError> {
    let text = match fs::read_to_string(path(home)) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error.into()),
    };
    Ok(text.lines().filter_map(|l| id_from_hex(l.trim())).collect())
}

fn save(home: &Home, ids: &BTreeSet<Id>) -> Result<(), DaemonError> {
    let mut text = String::new();
    for id in ids {
        text.push_str(&id_to_hex(id));
        text.push('\n');
    }
    fs::write(path(home), text)?;
    Ok(())
}

/// Put a journal away. It must be here.
pub fn put_away(home: &Home, id: &Id) -> Result<(), DaemonError> {
    if !journals::folder_for(home, id).is_dir() {
        return Err(DaemonError::NoSuchJournal(id_to_hex(id)));
    }
    let mut all = ids(home)?;
    all.insert(*id);
    save(home, &all)
}

/// Bring a journal back onto the list.
pub fn bring_back(home: &Home, id: &Id) -> Result<(), DaemonError> {
    let mut all = ids(home)?;
    all.remove(id);
    save(home, &all)
}

/// Journals on the list: every one here but those put away.
pub fn shown(home: &Home) -> Result<Vec<JournalInfo>, DaemonError> {
    let away = ids(home)?;
    let all = journals::list(home)?;
    Ok(all.into_iter().filter(|j| !away.contains(&j.id)).collect())
}

/// Journals put away that are still here, sorted by name.
pub fn hidden(home: &Home) -> Result<Vec<JournalInfo>, DaemonError> {
    let away = ids(home)?;
    let all = journals::list(home)?;
    Ok(all.into_iter().filter(|j| away.contains(&j.id)).collect())
}
