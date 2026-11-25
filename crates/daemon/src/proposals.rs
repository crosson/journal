//! Your open admin proposals in one journal, and the approvals pasted in
//! so far. Kept as text blocks in a small file until done or cancelled.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::DaemonError;

const FILE: &str = "proposals";
const TEMP_FILE: &str = "proposals.new";
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// Most proposals open at once in one journal.
pub const MAX_OPEN: usize = 20;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub proposals: Vec<PendingProposal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingProposal {
    pub block: String,
    pub approvals: Vec<String>,
}

/// The open proposals in `folder`. None yet, or a damaged or huge file,
/// means none.
pub fn load(folder: &Path) -> Result<Pending, DaemonError> {
    let file = match fs::File::open(folder.join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Pending::default()),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_FILE_BYTES {
        return Ok(Pending::default());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// Save to a new file first, then swap it in.
pub fn save(folder: &Path, pending: &Pending) -> Result<(), DaemonError> {
    let text = serde_json::to_string(pending).map_err(|_| DaemonError::BadSettings)?;
    let temp = folder.join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, folder.join(FILE))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn proposals_are_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), Pending::default());
        let pending = Pending {
            proposals: vec![PendingProposal {
                block: "jrnl-propose:a0".to_string(),
                approvals: vec!["jrnl-approve:a0".to_string()],
            }],
        };
        save(dir.path(), &pending).unwrap();
        assert_eq!(load(dir.path()).unwrap(), pending);
    }

    #[test]
    fn a_damaged_file_means_none() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(load(dir.path()).unwrap(), Pending::default());
    }
}
