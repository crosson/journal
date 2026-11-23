//! The data folder.
//!
//! ```text
//! <home>/
//!   me/           your device keys and identities
//!   identities/   everyone's identity logs (SPEC §13.7)
//!   journals/     one folder per journal
//! ```

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use crate::error::DaemonError;

#[derive(Debug, Clone)]
pub struct Home {
    dir: PathBuf,
}

impl Home {
    /// The data folder at `dir`. Nothing is made until `make_folders`.
    pub fn at(dir: PathBuf) -> Home {
        Home { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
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

    /// Make the folders, readable only by you.
    pub fn make_folders(&self) -> Result<(), DaemonError> {
        for dir in [
            self.dir.clone(),
            self.me_dir(),
            self.identities_dir(),
            self.journals_dir(),
        ] {
            make_private_dir(&dir)?;
        }
        Ok(())
    }
}

/// A folder only you can read (on Unix).
fn make_private_dir(dir: &Path) -> Result<(), DaemonError> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A new file only you can read (on Unix). Fails if it already exists.
pub fn create_private_file(path: &Path) -> Result<File, DaemonError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}
