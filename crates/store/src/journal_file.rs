//! The append-only file of signed envelopes for one journal (SPEC §13.7).

use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use journal_core::keys::SIGNATURE_LEN;
use journal_core::limits::MAX_ENTRY_BYTES;
use journal_core::{EntryError, SignedEnvelope, open_envelope};

use crate::error::StoreError;

pub const MAGIC: &[u8; 4] = b"JRNL";
pub const FILE_VERSION: u16 = 1;
const HEADER_LEN: u64 = 6;
const MAX_RECORD_LEN: u64 = (MAX_ENTRY_BYTES + SIGNATURE_LEN) as u64;
/// Fewer records than this aren't worth another thread.
const MIN_CHUNK: usize = 512;

/// An open journal file. Only one program can write it at a time.
#[derive(Debug)]
pub struct JournalFile {
    file: File,
    /// Where the next record goes.
    end: u64,
}

/// What we found when opening a journal file.
#[derive(Debug)]
pub struct Opened {
    pub file: JournalFile,
    /// Every entry in the file, in file order.
    pub entries: Vec<SignedEnvelope>,
    /// True if a cut-off last record was trimmed away.
    pub trimmed: bool,
}

impl JournalFile {
    /// Make a new, empty journal file. Fails if the file already exists.
    pub fn create(path: &Path) -> Result<JournalFile, StoreError> {
        let mut file = open_to_write(OpenOptions::new().create_new(true), path)?;
        let mut header = MAGIC.to_vec();
        header.extend_from_slice(&FILE_VERSION.to_be_bytes());
        file.write_all(&header)?;
        file.sync_all()?;
        Ok(JournalFile {
            file,
            end: HEADER_LEN,
        })
    }

    /// Open a journal file and read every entry in it.
    pub fn open(path: &Path) -> Result<Opened, StoreError> {
        let file = open_to_write(&mut OpenOptions::new(), path)?;
        let file_len = file.metadata()?.len();
        let mut reader = BufReader::new(&file);
        read_header(&mut reader, file_len)?;
        let records = read_records(&mut reader, file_len)?;
        drop(reader);
        let trimmed = records.end < file_len;
        if trimmed {
            file.set_len(records.end)?;
            file.sync_all()?;
        }
        Ok(Opened {
            file: JournalFile {
                file,
                end: records.end,
            },
            entries: records.entries,
            trimmed,
        })
    }

    /// Read a journal file someone gave us (say, on a USB stick) without
    /// changing it: no lock, and a cut-off end is skipped, not trimmed.
    pub fn read(path: &Path) -> Result<Vec<SignedEnvelope>, StoreError> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        let mut reader = BufReader::new(&file);
        read_header(&mut reader, file_len)?;
        Ok(read_records(&mut reader, file_len)?.entries)
    }

    /// The same as `read`, for a file already in memory. Also says where
    /// the last whole entry ends: `open` cuts a half-written entry off there,
    /// and a fuzz test checks that nothing good is cut.
    pub fn read_bytes(bytes: &[u8]) -> Result<(Vec<SignedEnvelope>, u64), StoreError> {
        let file_len = bytes.len() as u64;
        let mut reader = std::io::Cursor::new(bytes);
        read_header(&mut reader, file_len)?;
        let records = read_records(&mut reader, file_len)?;
        Ok((records.entries, records.end))
    }

    /// Add one entry to the end of the file and flush it to disk.
    pub fn append(&mut self, entry: &SignedEnvelope) -> Result<(), StoreError> {
        let bytes = entry.to_bytes();
        let len = u32::try_from(bytes.len()).map_err(|_| StoreError::BadLength(self.end))?;
        let mut record = len.to_be_bytes().to_vec();
        record.extend_from_slice(&bytes);
        if let Err(error) = self.write_at_end(&record) {
            // Drop any half-written record so later appends stay readable.
            let _ = self.file.set_len(self.end);
            return Err(error);
        }
        self.end += record.len() as u64;
        Ok(())
    }

    /// Replace everything in the file with these entries. Used for the small
    /// pending and refused files; a crash part way loses only some of them.
    pub fn rewrite(&mut self, entries: &[SignedEnvelope]) -> Result<(), StoreError> {
        self.file.set_len(HEADER_LEN)?;
        self.end = HEADER_LEN;
        for entry in entries {
            self.append(entry)?;
        }
        self.file.sync_all()?;
        Ok(())
    }

    fn write_at_end(&mut self, record: &[u8]) -> Result<(), StoreError> {
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(record)?;
        self.file.sync_data()?;
        Ok(())
    }
}

/// Open the file so no other program can write it while we have it,
/// but any program can still read it (see `read`).
fn open_to_write(options: &mut OpenOptions, path: &Path) -> Result<File, StoreError> {
    options.read(true).write(true);
    open_and_hold(options, path)
}

#[cfg(not(windows))]
fn open_and_hold(options: &OpenOptions, path: &Path) -> Result<File, StoreError> {
    let file = options.open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(StoreError::Locked),
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// On Windows a lock stops readers too. So instead we tell Windows who
/// may share the file: readers yes, writers no. Deletes stay allowed,
/// as they were before.
#[cfg(windows)]
fn open_and_hold(options: &mut OpenOptions, path: &Path) -> Result<File, StoreError> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    match options
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(path)
    {
        Ok(file) => Ok(file),
        Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
            Err(StoreError::Locked)
        }
        Err(error) => Err(error.into()),
    }
}

fn read_header(reader: &mut impl Read, file_len: u64) -> Result<(), StoreError> {
    if file_len < HEADER_LEN {
        return Err(StoreError::NotAJournalFile);
    }
    let mut header = [0u8; HEADER_LEN as usize];
    reader.read_exact(&mut header)?;
    if &header[..4] != MAGIC {
        return Err(StoreError::NotAJournalFile);
    }
    let version = u16::from_be_bytes([header[4], header[5]]);
    if version != FILE_VERSION {
        return Err(StoreError::UnknownFileVersion(version));
    }
    Ok(())
}

struct Records {
    entries: Vec<SignedEnvelope>,
    /// Where the last good record ends.
    end: u64,
}

/// Read records until the end of the file. A cut-off last record is left
/// out; any other bad record is an error.
fn read_records(reader: &mut impl Read, file_len: u64) -> Result<Records, StoreError> {
    let raw = read_raw_records(reader, file_len)?;
    let opened = open_all(&raw);
    let mut entries = Vec::with_capacity(raw.len());
    let mut end = raw
        .last()
        .map_or(HEADER_LEN, |(at, bytes)| at + 4 + bytes.len() as u64);
    for ((at, bytes), result) in raw.iter().zip(opened) {
        let record_end = at + 4 + bytes.len() as u64;
        match result {
            Ok(entry) => entries.push(entry),
            Err(_) if record_end == file_len => {
                end = *at;
                break;
            }
            Err(error) => return Err(StoreError::BadEntry(*at, error)),
        }
    }
    Ok(Records { entries, end })
}

/// Each whole record and where it starts. A cut-off last record is left out.
fn read_raw_records(
    reader: &mut impl Read,
    file_len: u64,
) -> Result<Vec<(u64, Vec<u8>)>, StoreError> {
    let mut records = Vec::new();
    let mut at = HEADER_LEN;
    loop {
        let left = file_len - at;
        if left < 4 {
            break;
        }
        let mut len_bytes = [0u8; 4];
        reader.read_exact(&mut len_bytes)?;
        let len = u64::from(u32::from_be_bytes(len_bytes));
        if len == 0 || len > MAX_RECORD_LEN {
            return Err(StoreError::BadLength(at));
        }
        if left - 4 < len {
            break;
        }
        let mut record = vec![0u8; len as usize];
        reader.read_exact(&mut record)?;
        records.push((at, record));
        at += 4 + len;
    }
    Ok(records)
}

/// Decode and check the signature of every record. Signature checks are
/// most of the time it takes to open a big journal, so they run on all cores.
fn open_all(raw: &[(u64, Vec<u8>)]) -> Vec<Result<SignedEnvelope, EntryError>> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let size = raw.len().div_ceil(cores).max(MIN_CHUNK);
    let open_chunk = |chunk: &[(u64, Vec<u8>)]| -> Vec<_> {
        chunk
            .iter()
            .map(|(_, bytes)| open_envelope(bytes))
            .collect()
    };
    if raw.len() <= size {
        return open_chunk(raw);
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = raw
            .chunks(size)
            .map(|chunk| (chunk, scope.spawn(move || open_chunk(chunk))))
            .collect();
        let mut opened = Vec::with_capacity(raw.len());
        for (chunk, worker) in workers {
            // A worker can't panic short of a bug; then redo its chunk here.
            let results = worker.join().unwrap_or_else(|_| open_chunk(chunk));
            opened.extend(results);
        }
        opened
    })
}
