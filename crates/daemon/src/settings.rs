//! Your own choices for one journal, kept in `settings.json` in its
//! folder: how you sort, which drawers are open, and what you have read.
//! Only this machine uses it; it is never shared.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use journal_core::Id;
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::hex::id_to_hex;
use crate::read::Sort;

const FILE: &str = "settings.json";
const TEMP_FILE: &str = "settings.json.new";

/// A bigger file is not read; you start fresh instead.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Past this many read marks, the oldest fold into `read_before`.
pub const MAX_READ_MARKS: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub sort: Sort,
    /// Posts with no activity after this time count as read.
    pub read_before: u64,
    /// Each post's last activity when you last opened it, by post ID.
    read: BTreeMap<String, u64>,
    /// Drawers you opened (true) or closed (false), by topic or post ID.
    drawers: BTreeMap<String, bool>,
}

impl Settings {
    /// Fresh settings: everything up to `now` counts as read, so a journal
    /// you just joined isn't covered in dots.
    pub fn fresh(now: u64) -> Settings {
        Settings {
            read_before: now,
            ..Settings::default()
        }
    }

    /// Has the post had activity since you last opened it?
    pub fn is_unread(&self, post: &Id, last_activity: u64) -> bool {
        let seen = self.read.get(&id_to_hex(post)).copied();
        last_activity > seen.unwrap_or(0).max(self.read_before)
    }

    pub fn mark_read(&mut self, post: &Id, last_activity: u64) {
        self.read.insert(id_to_hex(post), last_activity);
        self.fold_old_marks();
    }

    /// Open or closed, if you ever chose. None means use the default.
    pub fn drawer(&self, id: &Id) -> Option<bool> {
        self.drawers.get(&id_to_hex(id)).copied()
    }

    pub fn set_drawer(&mut self, id: &Id, open: bool) {
        self.drawers.insert(id_to_hex(id), open);
    }

    /// Keep the file small: drop the oldest marks and move `read_before`
    /// up to cover them. A few old posts may look read; none look unread.
    fn fold_old_marks(&mut self) {
        while self.read.len() > MAX_READ_MARKS {
            let oldest = self
                .read
                .iter()
                .min_by_key(|(_, time)| **time)
                .map(|(key, time)| (key.clone(), *time));
            let Some((key, time)) = oldest else {
                return;
            };
            self.read.remove(&key);
            self.read_before = self.read_before.max(time);
        }
    }
}

/// Your settings for the journal in `folder`. If there are none yet, or
/// the file is damaged or too big, you start fresh as of `now`.
pub fn load(folder: &Path, now: u64) -> Result<Settings, DaemonError> {
    let file = match fs::File::open(folder.join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Settings::fresh(now)),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    let too_big = text.len() as u64 > MAX_FILE_BYTES;
    if read.is_err() || too_big {
        return Ok(Settings::fresh(now));
    }
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| Settings::fresh(now)))
}

/// Save to a new file first, then swap it in, so a crash never leaves
/// half a file.
pub fn save(folder: &Path, settings: &Settings) -> Result<(), DaemonError> {
    let text = serde_json::to_string(settings).map_err(|_| DaemonError::BadSettings)?;
    let temp = folder.join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, folder.join(FILE))?;
    Ok(())
}
