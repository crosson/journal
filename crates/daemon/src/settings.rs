//! Your own choices for one journal, kept in `settings.json` in its
//! folder: how you sort, which drawers are open, and what you have read.
//! Only this machine uses it; it is never shared.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use journal_core::Id;
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::hex::{id_from_hex, id_to_hex};
use crate::notices::NotifyLevel;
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
    /// How much to be told about (SPEC §12.1).
    pub notify: NotifyLevel,
    /// Posts you watch besides your own, by ID.
    watched: BTreeSet<String>,
    /// Notices you have seen: the entry's ID and its claimed time.
    seen: BTreeMap<String, u64>,
    /// Notices from before this time count as seen.
    seen_before: u64,
    /// Posts you hid just for yourself (SPEC §9.5), by ID.
    hidden: BTreeSet<String>,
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

    pub fn is_watched(&self, post: &Id) -> bool {
        self.watched.contains(&id_to_hex(post))
    }

    pub fn set_watched(&mut self, post: &Id, on: bool) {
        let key = id_to_hex(post);
        if on {
            self.watched.insert(key);
        } else {
            self.watched.remove(&key);
        }
    }

    /// The posts you watch.
    pub fn watched(&self) -> BTreeSet<Id> {
        self.watched
            .iter()
            .filter_map(|hex| id_from_hex(hex))
            .collect()
    }

    pub fn is_hidden(&self, post: &Id) -> bool {
        self.hidden.contains(&id_to_hex(post))
    }

    pub fn set_hidden(&mut self, post: &Id, on: bool) {
        let key = id_to_hex(post);
        if on {
            self.hidden.insert(key);
        } else {
            self.hidden.remove(&key);
        }
    }

    /// The posts you hid.
    pub fn hidden(&self) -> BTreeSet<Id> {
        self.hidden
            .iter()
            .filter_map(|hex| id_from_hex(hex))
            .collect()
    }

    /// Has this notice been seen? Old ones from before you came count too.
    pub fn is_seen(&self, notice: &Id, time: u64) -> bool {
        let cutoff = self.read_before.max(self.seen_before);
        time <= cutoff || self.seen.contains_key(&id_to_hex(notice))
    }

    pub fn mark_seen(&mut self, notice: &Id, time: u64) {
        self.seen.insert(id_to_hex(notice), time);
        while self.seen.len() > MAX_READ_MARKS {
            let oldest = self
                .seen
                .iter()
                .min_by_key(|(_, time)| **time)
                .map(|(key, time)| (key.clone(), *time));
            let Some((key, time)) = oldest else {
                return;
            };
            self.seen.remove(&key);
            self.seen_before = self.seen_before.max(time);
        }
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
