//! The node key: this machine's network identity, one per home (SPEC §4.9).
//! It never signs entries.

use std::fs;
use std::io::Write;

use crate::error::CliError;
use crate::hex::{from_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::sign::random_32;

/// Read the node key, making one the first time. Only the owner may read it.
pub fn node_key(home: &Home) -> Result<[u8; 32], CliError> {
    let path = home.dir().join("node");
    if path.exists() {
        let text = fs::read_to_string(&path)?;
        return from_hex(text.trim())
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(CliError::BadNodeKeyFile);
    }
    if !home.is_set_up() {
        return Err(CliError::NotSetUp);
    }
    let key = random_32()?;
    let mut file = create_private_file(&path)?;
    writeln!(file, "{}", to_hex(&key))?;
    Ok(key)
}
