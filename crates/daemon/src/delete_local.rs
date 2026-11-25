//! Deleting a journal from this computer (SPEC §12.2). Local only: it is
//! not leaving, and no peer hears about it.

use std::fs;

use journal_core::Id;

use crate::error::DaemonError;
use crate::hex::id_to_hex;
use crate::home::Home;
use crate::journals::{self, JournalInfo, branch_in, folder_for};
use crate::me;
use crate::put_away;

/// Other journals here that use the same identity, so its key stays.
pub fn sharing_key(home: &Home, id: &Id) -> Result<Vec<JournalInfo>, DaemonError> {
    let Ok(branch) = branch_in(home, id) else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for other in journals::list(home)? {
        if other.id != *id && branch_in(home, &other.id).ok() == Some(branch) {
            found.push(other);
        }
    }
    Ok(found)
}

/// Delete the journal's folder, and its identity's key unless another
/// journal here still uses it. Sync must have stopped serving it first.
pub fn delete_local(home: &Home, id: &Id) -> Result<(), DaemonError> {
    let folder = folder_for(home, id);
    if !folder.is_dir() {
        return Err(DaemonError::NoSuchJournal(id_to_hex(id)));
    }
    let branch = branch_in(home, id).ok();
    let keep_key = !sharing_key(home, id)?.is_empty();
    fs::remove_dir_all(&folder)?;
    put_away::bring_back(home, id)?;
    if let Some(branch) = branch
        && !keep_key
    {
        me::forget_key(home, branch)?;
    }
    Ok(())
}
