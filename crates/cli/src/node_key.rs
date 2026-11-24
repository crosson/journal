//! The node key: this machine's network identity, one per home (SPEC §4.9).

use crate::error::CliError;
use journal_daemon::Home;

/// The node key, made the first time. The CLI makes one only in a home
/// that is set up.
pub fn node_key(home: &Home) -> Result<[u8; 32], CliError> {
    if !crate::seed_file::is_set_up(home) && !home.dir().join("node").exists() {
        return Err(CliError::NotSetUp);
    }
    Ok(journal_daemon::node_key::node_key(home)?)
}
