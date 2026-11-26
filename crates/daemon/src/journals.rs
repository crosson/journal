//! Your journals: making them, finding them by name or ID, opening them.
//!
//! Each journal folder (SPEC §13.7) also holds two small local files:
//! `me`, the branch of the identity you use there, and `name`, so listing
//! never has to open (and lock) the journal itself.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use journal_core::cbor::Value;
use journal_core::journal::{Admission, Identities, JournalFacts, Knobs, Visibility};
use journal_core::registry::journal_words_key;
use journal_core::{Id, Seed, SignedEnvelope};
use journal_store::{IdentityStore, JournalStore, Laps};
use journal_sync::activity::Activity;
use journal_sync::net::Shared;
use journal_sync::peers::KnownPeers;
use journal_sync::session::{Local, Me};

use crate::error::DaemonError;
use crate::hex::{digest_hex, id_to_hex};
use crate::home::Home;
use crate::me::{self, MyIdentity};
use crate::sign::{Draft, sign_draft};

/// An open journal, with the identity you use in it.
pub struct OpenJournal {
    pub store: JournalStore,
    pub me: MyIdentity,
    pub identities: Identities,
}

/// A journal you have, for listing.
pub struct JournalInfo {
    pub id: Id,
    pub name: String,
}

/// Found a journal: a fresh identity for you, then the genesis.
/// A private journal is shared only with members (SPEC §6.7).
pub fn create(
    home: &Home,
    seed: &Seed,
    name: &str,
    private: bool,
) -> Result<OpenJournal, DaemonError> {
    let mut knobs = Knobs::defaults();
    if private {
        knobs.visibility = Visibility::Private;
        knobs.admission = Admission::Invite;
    }
    create_with(home, seed, name, "", knobs, None)
}

/// Found a journal with these knobs. `time` None means now; only the demo
/// tool picks a time in the past.
pub fn create_with(
    home: &Home,
    seed: &Seed,
    name: &str,
    description: &str,
    knobs: Knobs,
    time: Option<u64>,
) -> Result<OpenJournal, DaemonError> {
    let me = me::new_identity(home, seed)?;
    let facts = JournalFacts::Genesis {
        admins: vec![me.id],
        knobs,
        parent: None,
    };
    let (genesis, body) = sign_genesis_at(&me, &facts, name, description, None, time)?;
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let folder = folder_for(home, &genesis.id);
    let owners = my_ids(home)?;
    let store = JournalStore::create(&folder, &genesis, &body, &identities, &owners)?;
    save_local_files(&folder, &me, name)?;
    Ok(OpenJournal {
        store,
        me,
        identities,
    })
}

/// Sign a genesis as you, named `name`. A new volume also says its
/// `volume` number. Returns it and its body.
pub fn sign_genesis(
    me: &MyIdentity,
    facts: &JournalFacts,
    name: &str,
    volume: Option<u64>,
) -> Result<(SignedEnvelope, Vec<u8>), DaemonError> {
    sign_genesis_at(me, facts, name, "", volume, None)
}

fn sign_genesis_at(
    me: &MyIdentity,
    facts: &JournalFacts,
    name: &str,
    description: &str,
    volume: Option<u64>,
    time: Option<u64>,
) -> Result<(SignedEnvelope, Vec<u8>), DaemonError> {
    let mut words = vec![
        (
            Value::Uint(journal_words_key::NAME),
            Value::Text(name.to_string()),
        ),
        (
            Value::Uint(journal_words_key::DESCRIPTION),
            Value::Text(description.to_string()),
        ),
    ];
    if let Some(volume) = volume {
        words.push((Value::Uint(journal_words_key::VOLUME), Value::Uint(volume)));
    }
    let words = Value::Map(words);
    let draft = Draft {
        log: None,
        author: Some(me.id),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: 0,
        prev: None,
        parents: Vec::new(),
        words: Some(words),
        not_before: 0,
        time,
    };
    let signed = sign_draft(draft, &me.device)?;
    let body = signed.body.ok_or(DaemonError::NotAccepted)?;
    Ok((signed.entry, body))
}

/// The two small local files in a journal folder: which identity is yours
/// there, and the journal's name.
pub fn save_local_files(folder: &Path, me: &MyIdentity, name: &str) -> Result<(), DaemonError> {
    fs::write(folder.join("me"), me.branch.to_string())?;
    fs::write(folder.join("name"), name)?;
    Ok(())
}

/// Open a journal by its name or the start of its ID.
pub fn open(home: &Home, which: &str) -> Result<OpenJournal, DaemonError> {
    open_timed(home, which, &mut Laps::start())
}

/// Open, noting how long each part took in `laps`.
pub fn open_timed(home: &Home, which: &str, laps: &mut Laps) -> Result<OpenJournal, DaemonError> {
    let id = find(home, which)?;
    let folder = folder_for(home, &id);
    let me = me_in(home, &id).map_err(|_| DaemonError::NotYours(which.to_string()))?;
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let owners = my_ids(home)?;
    laps.lap("read identities");
    let store = JournalStore::open_timed(&folder, &id, &identities, &owners, laps)?;
    Ok(OpenJournal {
        store,
        me,
        identities,
    })
}

/// The identity of yours that you use in this journal.
pub fn me_in(home: &Home, journal: &Id) -> Result<MyIdentity, DaemonError> {
    let branch = branch_in(home, journal)?;
    me::list(home)?
        .into_iter()
        .find(|m| m.branch == branch)
        .ok_or(DaemonError::NotYours(digest_hex(journal)))
}

/// The seed branch of the identity you use in this journal.
pub fn branch_in(home: &Home, journal: &Id) -> Result<u32, DaemonError> {
    let branch_text = fs::read_to_string(folder_for(home, journal).join("me"))?;
    branch_text
        .trim()
        .parse()
        .map_err(|_| DaemonError::NotYours(digest_hex(journal)))
}

/// Hand an open journal over to be shared by sync and the app. Your
/// identity goes with it, so you can still write and log in.
pub fn share(home: &Home, open: OpenJournal, peers: KnownPeers) -> Result<Shared, DaemonError> {
    let local = Local {
        store: open.store,
        identity_store: IdentityStore::open(&home.identities_dir())?,
        identities: open.identities,
        me: Some(Me {
            identity: open.me.id,
            device: open.me.device,
        }),
        peers,
        activity: Activity::default(),
    };
    Ok(Arc::new(Mutex::new(local)))
}

/// Every journal in this home, sorted by name.
pub fn list(home: &Home) -> Result<Vec<JournalInfo>, DaemonError> {
    let mut found = Vec::new();
    for id in journal_ids(home)? {
        found.push(JournalInfo {
            id,
            name: name_of(home, &id)?,
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    Ok(found)
}

/// A journal by exact name, or by an ID prefix of at least 4 hex digits.
pub fn find(home: &Home, which: &str) -> Result<Id, DaemonError> {
    let all = list(home)?;
    let by_name: Vec<Id> = all
        .iter()
        .filter(|j| j.name == which)
        .map(|j| j.id)
        .collect();
    let by_id: Vec<Id> = all
        .iter()
        .filter(|j| which.len() >= 4 && digest_hex(&j.id).starts_with(which))
        .map(|j| j.id)
        .collect();
    let matches = if by_name.is_empty() { by_id } else { by_name };
    match matches.as_slice() {
        [one] => Ok(*one),
        [] => Err(DaemonError::NoSuchJournal(which.to_string())),
        _ => Err(DaemonError::TooManyMatches(which.to_string())),
    }
}

/// The name saved when the journal was made or joined. Renames come with
/// `journal.knobs` support.
fn name_of(home: &Home, id: &Id) -> Result<String, DaemonError> {
    let path = folder_for(home, id).join("name");
    Ok(fs::read_to_string(path).unwrap_or_default())
}

fn journal_ids(home: &Home) -> Result<Vec<Id>, DaemonError> {
    let mut found = Vec::new();
    for item in fs::read_dir(home.journals_dir())? {
        let name = item?.file_name();
        if let Some(id) = name.to_str().and_then(crate::hex::id_from_hex) {
            found.push(id);
        }
    }
    Ok(found)
}

pub fn folder_for(home: &Home, id: &Id) -> PathBuf {
    home.journals_dir().join(id_to_hex(id))
}

/// All your identities: the store keeps your own pruned words (SPEC §9.5).
pub fn my_ids(home: &Home) -> Result<BTreeSet<Id>, DaemonError> {
    Ok(me::list(home)?.iter().map(|m| m.id).collect())
}
