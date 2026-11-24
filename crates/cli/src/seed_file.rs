//! The CLI's home and its seed file. The CLI keeps the seed unencrypted
//! in `<home>/seed` (SPEC §3): for testing only.

use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};

use journal_core::Seed;
use journal_daemon::Home;
use journal_daemon::home::create_private_file;
use journal_daemon::seed_store::{SeedState, seed_state};

use crate::error::CliError;

/// `--home DIR` if given, else `~/.journal`.
pub fn find_home(given: Option<PathBuf>) -> Result<Home, CliError> {
    let dir = match given {
        Some(dir) => dir,
        None => env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".journal"))
            .ok_or(CliError::NoHome)?,
    };
    Ok(Home::at(dir))
}

pub fn seed_file(home: &Home) -> PathBuf {
    home.dir().join("seed")
}

/// A seed is here: the CLI's plain one, or one the app sealed.
pub fn is_set_up(home: &Home) -> bool {
    seed_state(home) != SeedState::None
}

/// Make the folders and save the seed. Fails if a seed is already there.
pub fn set_up(home: &Home, seed: &Seed) -> Result<(), CliError> {
    if is_set_up(home) {
        return Err(CliError::AlreadySetUp);
    }
    home.make_folders()?;
    write_seed(&seed_file(home), seed)
}

fn write_seed(path: &Path, seed: &Seed) -> Result<(), CliError> {
    let mut file = create_private_file(path)?;
    file.write_all(seed.to_words().as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

pub fn read_seed(home: &Home) -> Result<Seed, CliError> {
    match seed_state(home) {
        SeedState::None => return Err(CliError::NotSetUp),
        SeedState::Sealed => return Err(CliError::SeedSealed),
        SeedState::Plain => {}
    }
    let words = std::fs::read_to_string(seed_file(home))?;
    Seed::from_words(&words).map_err(CliError::BadSeedFile)
}
