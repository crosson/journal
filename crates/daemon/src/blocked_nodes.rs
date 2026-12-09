//! Nodes you blocked by hand (SPEC §15.4), kept for this computer in
//! `blocked-nodes`: one node ID per line, as lowercase hex. Only this
//! machine uses it. A blocked node learns it only when it tries to sync.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;

use crate::error::DaemonError;
use crate::hex::{from_hex, to_hex};
use crate::home::Home;

const FILE: &str = "blocked-nodes";
const TEMP_FILE: &str = "blocked-nodes.new";

/// At most this many; a block past it is refused.
pub const MAX_BLOCKED: usize = 1000;
/// A bigger file is not read: one line is 65 bytes.
const MAX_FILE_BYTES: u64 = (MAX_BLOCKED as u64) * 65;

pub type Node = [u8; 32];

/// Your blocks for sync to use. A damaged or huge file means none, so the
/// app always starts.
pub fn load(home: &Home) -> BTreeSet<Node> {
    read(home).unwrap_or_default()
}

/// Your blocks, or an error if the file can't be read, so a change never
/// saves over blocks we could not see.
pub fn read(home: &Home) -> Result<BTreeSet<Node>, DaemonError> {
    let file = match fs::File::open(home.dir().join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(_) => return Err(DaemonError::BadBlockedFile),
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_FILE_BYTES {
        return Err(DaemonError::BadBlockedFile);
    }
    Ok(text
        .lines()
        .filter_map(|line| from_hex(line.trim())?.try_into().ok())
        .take(MAX_BLOCKED)
        .collect())
}

/// Save to a new file first, then swap it in.
pub fn save(home: &Home, nodes: &BTreeSet<Node>) -> Result<(), DaemonError> {
    if nodes.len() > MAX_BLOCKED {
        return Err(DaemonError::TooManyBlocked);
    }
    let text: String = nodes.iter().map(|node| to_hex(node) + "\n").collect();
    let temp = home.dir().join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, home.dir().join(FILE))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_saved_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        assert!(load(&home).is_empty());
        let nodes = BTreeSet::from([[1; 32], [2; 32]]);
        save(&home, &nodes).unwrap();
        assert_eq!(load(&home), nodes);
    }

    #[test]
    fn odd_lines_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let good = to_hex(&[1; 32]);
        let text = format!(
            "{good}\nhello\n{}\n{}\n",
            good.to_uppercase(),
            "ab".repeat(31)
        );
        fs::write(dir.path().join(FILE), text).unwrap();
        assert_eq!(load(&home), BTreeSet::from([[1; 32]]));
    }

    #[test]
    fn hand_edited_lines_may_have_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let text = format!("  {} \r\n", to_hex(&[1; 32]));
        fs::write(dir.path().join(FILE), text).unwrap();
        assert_eq!(load(&home), BTreeSet::from([[1; 32]]));
    }

    #[test]
    fn a_huge_file_means_none() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let line = to_hex(&[1; 32]) + "\n";
        fs::write(dir.path().join(FILE), line.repeat(MAX_BLOCKED + 1)).unwrap();
        assert!(load(&home).is_empty());
        assert!(read(&home).is_err());
        let too_many: BTreeSet<Node> = (0..=MAX_BLOCKED as u16)
            .map(|n| {
                let mut node = [0; 32];
                node[..2].copy_from_slice(&n.to_be_bytes());
                node
            })
            .collect();
        assert!(save(&home, &too_many).is_err());
    }
}
