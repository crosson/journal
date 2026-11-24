//! Bodies on disk, one zstd file per `body_hash` (SPEC §13.7).

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use journal_core::Id;
use journal_core::limits::MAX_ENTRY_BYTES;

use crate::error::StoreError;
use crate::hex::id_to_hex;

const ZSTD_LEVEL: i32 = 3;
/// zstd can make data a little bigger; no honest file is past this.
const MAX_FILE_BYTES: u64 = (MAX_ENTRY_BYTES + 1024) as u64;

/// A folder of bodies, each named by its hash.
#[derive(Debug)]
pub struct BodyStore {
    dir: PathBuf,
}

impl BodyStore {
    /// Use this folder, making it if needed.
    pub fn open(dir: &Path) -> Result<BodyStore, StoreError> {
        fs::create_dir_all(dir)?;
        Ok(BodyStore {
            dir: dir.to_path_buf(),
        })
    }

    /// Save a body and return its hash. Saving the same body twice is fine.
    pub fn put(&self, bytes: &[u8]) -> Result<Id, StoreError> {
        if bytes.len() > MAX_ENTRY_BYTES {
            return Err(StoreError::BodyTooLarge);
        }
        let hash = Id::hash_of(bytes);
        let path = self.path_for(&hash);
        if path.exists() {
            return Ok(hash);
        }
        let packed = zstd::bulk::compress(bytes, ZSTD_LEVEL)?;
        write_whole_file(&path, &packed)?;
        Ok(hash)
    }

    /// The body with this hash, or None if we don't have it.
    pub fn get(&self, hash: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.path_for(hash);
        let packed = match read_capped(&path) {
            Ok(packed) => packed,
            Err(StoreError::Io(ErrorKind::NotFound)) => return Ok(None),
            Err(error) => return Err(error),
        };
        // The cap stops a small file from unpacking into a huge one.
        let bytes = zstd::bulk::decompress(&packed, MAX_ENTRY_BYTES)
            .map_err(|_| StoreError::BodyDamaged(*hash))?;
        if Id::hash_of(&bytes) != *hash {
            return Err(StoreError::BodyDamaged(*hash));
        }
        Ok(Some(bytes))
    }

    pub fn has(&self, hash: &Id) -> bool {
        self.path_for(hash).exists()
    }

    /// Drop a body for good. Returns false if we didn't have it.
    pub fn remove(&self, hash: &Id) -> Result<bool, StoreError> {
        match fs::remove_file(self.path_for(hash)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Bodies go in small sub-folders so no one folder gets huge.
    fn path_for(&self, hash: &Id) -> PathBuf {
        let name = id_to_hex(hash);
        self.dir.join(&name[2..4]).join(name)
    }
}

/// Write to a temp file, then rename, so a crash never leaves half a body.
fn write_whole_file(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let Some(folder) = path.parent() else {
        return Err(StoreError::Io(ErrorKind::InvalidInput));
    };
    fs::create_dir_all(folder)?;
    let temp = path.with_extension("tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, path)?;
    sync_folder(folder)
}

/// Make the rename last through a power cut.
#[cfg(unix)]
fn sync_folder(folder: &Path) -> Result<(), StoreError> {
    File::open(folder)?.sync_all()?;
    Ok(())
}

/// Windows can't flush a folder, and NTFS keeps renames safe on its own.
#[cfg(not(unix))]
fn sync_folder(_folder: &Path) -> Result<(), StoreError> {
    Ok(())
}

fn read_capped(path: &Path) -> Result<Vec<u8>, StoreError> {
    let len = fs::metadata(path)?.len();
    if len > MAX_FILE_BYTES {
        return Err(StoreError::BodyTooLarge);
    }
    Ok(fs::read(path)?)
}
