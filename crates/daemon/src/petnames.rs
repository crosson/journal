//! Petnames: your own names for people, like "Dave from the track"
//! (SPEC §5.4). The only names you can fully trust, so they stay on this
//! machine in `petnames.json` in your home folder. No two people may share
//! one, or it would stop telling them apart.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};

use journal_core::Id;
use journal_core::text::check_line;
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::hex::id_to_hex;
use crate::home::Home;

const FILE: &str = "petnames.json";
const TEMP_FILE: &str = "petnames.json.new";

/// A bigger file is not read; you start with none instead.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// As long as a display name may be (SPEC §13.8).
pub const MAX_PETNAME_CHARS: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Petnames {
    /// Identity ID as hex -> your name for them.
    names: BTreeMap<String, String>,
}

/// Why a petname was not set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetnameError {
    /// Blank, too long, or has characters names may not have.
    Bad,
    /// Someone else has it. Here is a free one to use instead.
    Taken { suggestion: String },
}

impl Petnames {
    pub fn get(&self, id: &Id) -> Option<&str> {
        self.names.get(&id_to_hex(id)).map(String::as_str)
    }

    /// Every petname, by ID as hex, for the app to show.
    pub fn all(&self) -> &BTreeMap<String, String> {
        &self.names
    }

    /// Give someone a petname. It must be free: no one else may have it,
    /// ignoring case and spaces at the ends.
    pub fn set(&mut self, id: &Id, name: &str) -> Result<(), PetnameError> {
        let name = name.trim();
        if check_line(name, MAX_PETNAME_CHARS).is_err() {
            return Err(PetnameError::Bad);
        }
        let key = id_to_hex(id);
        if self.taken_by_other(&key, name) {
            return Err(PetnameError::Taken {
                suggestion: self.free_name(&key, name),
            });
        }
        self.names.insert(key, name.to_string());
        Ok(())
    }

    pub fn remove(&mut self, id: &Id) {
        self.names.remove(&id_to_hex(id));
    }

    /// The first time you trust someone (say, by replying to them), they
    /// get a petname at once, so a later lookalike stands out. Someone who
    /// has one keeps it. Returns true if a name was added.
    pub fn remember(&mut self, id: &Id, default: &str) -> bool {
        let key = id_to_hex(id);
        if self.names.contains_key(&key) {
            return false;
        }
        let name = self.free_name(&key, default);
        self.names.insert(key, name);
        true
    }

    fn taken_by_other(&self, key: &str, name: &str) -> bool {
        let wanted = name.to_lowercase();
        self.names
            .iter()
            .any(|(other, used)| other != key && used.trim().to_lowercase() == wanted)
    }

    /// `name`, or "name (2)", "name (3)", and so on: the first one free.
    fn free_name(&self, key: &str, name: &str) -> String {
        let mut count = 1;
        let mut candidate = name.to_string();
        while self.taken_by_other(key, &candidate) {
            count += 1;
            candidate = format!("{name} ({count})");
        }
        candidate
    }
}

/// Your petnames. None yet, or a damaged or huge file, means none.
pub fn load(home: &Home) -> Result<Petnames, DaemonError> {
    let file = match fs::File::open(home.dir().join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Petnames::default()),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_FILE_BYTES {
        return Ok(Petnames::default());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// Save to a new file first, then swap it in.
pub fn save(home: &Home, petnames: &Petnames) -> Result<(), DaemonError> {
    let text = serde_json::to_string(petnames).map_err(|_| DaemonError::BadSettings)?;
    let temp = home.dir().join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, home.dir().join(FILE))?;
    Ok(())
}
