//! Personal mutes (SPEC §9.5): people you muted, kept once for this
//! computer in `mutes.json`, since one identity is the same person in
//! every journal. Posts you hid are per journal, in its settings.
//! Only this machine uses these; nobody is told.

use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read};

use journal_core::Id;
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::hex::{id_from_hex, id_to_hex};
use crate::home::Home;

const FILE: &str = "mutes.json";
const TEMP_FILE: &str = "mutes.json.new";

/// A bigger file is not read; you start with none instead.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mutes {
    /// Identity IDs as hex.
    people: BTreeSet<String>,
}

impl Mutes {
    pub fn is_muted(&self, id: &Id) -> bool {
        self.people.contains(&id_to_hex(id))
    }

    pub fn set(&mut self, id: &Id, muted: bool) {
        let key = id_to_hex(id);
        if muted {
            self.people.insert(key);
        } else {
            self.people.remove(&key);
        }
    }

    /// The people you muted.
    pub fn people(&self) -> BTreeSet<Id> {
        self.people
            .iter()
            .filter_map(|hex| id_from_hex(hex))
            .collect()
    }
}

/// What to leave out of your lists and notices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Muted {
    pub people: BTreeSet<Id>,
    pub posts: BTreeSet<Id>,
}

impl Muted {
    /// Is this post left out, because you hid it or muted its author?
    pub fn hides_post(&self, post: &Id, author: &Id) -> bool {
        self.posts.contains(post) || self.people.contains(author)
    }
}

/// Your mutes. None yet, or a damaged or huge file, means none.
pub fn load(home: &Home) -> Result<Mutes, DaemonError> {
    let file = match fs::File::open(home.dir().join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Mutes::default()),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_FILE_BYTES {
        return Ok(Mutes::default());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// Save to a new file first, then swap it in.
pub fn save(home: &Home, mutes: &Mutes) -> Result<(), DaemonError> {
    let text = serde_json::to_string(mutes).map_err(|_| DaemonError::BadSettings)?;
    let temp = home.dir().join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, home.dir().join(FILE))?;
    Ok(())
}
