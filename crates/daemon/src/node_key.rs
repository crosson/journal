//! The node key: this machine's network identity, one per home (SPEC §4.9).
//! It never signs entries.

use journal_core::Zeroizing;
use std::fs;
use std::io::Write;

use crate::error::DaemonError;
use crate::hex::{from_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::sign::random_32;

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
