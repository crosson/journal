//! The data folder: `~/.journal` unless `--home` says otherwise.
//!
//! ```text
//! ~/.journal/
//!   seed          your 24 words (testing tool only: not encrypted)
//!   me/           your device keys and identities
//!   identities/   everyone's identity logs (SPEC §13.7)
//!   journals/     one folder per journal
//! ```

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use journal_core::Seed;

use crate::error::CliError;

#[derive(Debug, Clone)]
pub struct Home {
    dir: PathBuf,
}

impl Home {
    /// `--home DIR` if given, else `~/.journal`.
    pub fn find(given: Option<PathBuf>) -> Result<Home, CliError> {
        let dir = match given {
            Some(dir) => dir,
            None => env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".journal"))
                .ok_or(CliError::NoHome)?,
        };
        Ok(Home { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn seed_file(&self) -> PathBuf {
        self.dir.join("seed")
    }

    pub fn me_dir(&self) -> PathBuf {
        self.dir.join("me")
    }

    pub fn identities_dir(&self) -> PathBuf {
        self.dir.join("identities")
    }

    pub fn journals_dir(&self) -> PathBuf {
        self.dir.join("journals")
    }

    pub fn is_set_up(&self) -> bool {
        self.seed_file().exists()
    }

    /// Make the folders and save the seed. Fails if a seed is already there.
    pub fn set_up(&self, seed: &Seed) -> Result<(), CliError> {
        if self.is_set_up() {
            return Err(CliError::AlreadySetUp);
        }
        for dir in [
            self.dir.clone(),
            self.me_dir(),
            self.identities_dir(),
            self.journals_dir(),
        ] {
            make_private_dir(&dir)?;
        }
        let mut file = create_private_file(&self.seed_file())?;
        file.write_all(seed.to_words().as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    }

    pub fn read_seed(&self) -> Result<Seed, CliError> {
        if !self.is_set_up() {
            return Err(CliError::NotSetUp);
        }
        let words = fs::read_to_string(self.seed_file())?;
        Seed::from_words(&words).map_err(CliError::BadSeedFile)
    }
}

/// A folder only you can read (on Unix).
fn make_private_dir(dir: &Path) -> Result<(), CliError> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A new file only you can read (on Unix). Fails if it already exists.
pub fn create_private_file(path: &Path) -> Result<File, CliError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}
