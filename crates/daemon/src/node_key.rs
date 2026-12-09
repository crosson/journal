//! The node key: this machine's network identity, one per home (SPEC §4.9).
//! It never signs entries.

use journal_core::Zeroizing;
use std::fs;
use std::io::Write;

use crate::error::DaemonError;
use crate::hex::{from_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::sign::random_32;

/// This machine's node ID, even when sync is off.
pub fn our_node_id(home: &Home) -> Result<[u8; 32], DaemonError> {
    Ok(crate::node::node_id(&node_key(home)?))
}

/// Read the node key, making one the first time. Only the owner may read it.
pub fn node_key(home: &Home) -> Result<[u8; 32], DaemonError> {
    let path = home.dir().join("node");
    if path.exists() {
        let text = Zeroizing::new(fs::read_to_string(&path)?);
        let bytes = Zeroizing::new(from_hex(text.trim()).ok_or(DaemonError::BadNodeKeyFile)?);
        return bytes
            .as_slice()
            .try_into()
            .map_err(|_| DaemonError::BadNodeKeyFile);
    }
    let key = random_32()?;
    let mut file = create_private_file(&path)?;
    writeln!(file, "{}", *Zeroizing::new(to_hex(&key)))?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_node_id_stays_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let first = our_node_id(&home).unwrap();
        assert_eq!(our_node_id(&home).unwrap(), first);
        assert_eq!(first, crate::node::node_id(&node_key(&home).unwrap()));
    }
}
