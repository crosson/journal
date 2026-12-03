//! Importing an identity made on a website (SPEC §4.4): the 24 words and the
//! journal's link. Fetch the journal, find the member those words made,
//! take it on here, rotate so the browser's root is dead, give this
//! computer a cert, and turn off the devices not kept.

use std::collections::BTreeSet;
use std::fs;

use journal_core::identity::{DeviceCert, DeviceKind, IdentityFacts, JournalScope};
use journal_core::{Id, PublicKey, Seed};
use journal_store::{IdentityStore, JournalStore};

use crate::devices::add_to_log;
use crate::error::DaemonError;
use crate::follow;
use crate::home::Home;
use crate::journals::folder_for;
use crate::me::{self, APP_ACTIONS, MyIdentity, YEAR_MS, root_number};
use crate::rotate::rotate;
use crate::turn_off::{last_entries, turn_off};

/// A web sign-up is always identity 0 of its seed.
const WEB_BRANCH: u32 = 0;

/// Who the words made, and their devices: shown before importing.
#[derive(Debug, Clone)]
pub struct ImportFound {
    pub identity: Id,
    pub devices: Vec<ImportDevice>,
}

/// One of their live devices.
#[derive(Debug, Clone)]
pub struct ImportDevice {
    pub cert: Id,
    pub key: PublicKey,
    pub label: String,
    pub kind: DeviceKind,
}

/// Find the member of `journal`, which this home follows, that these words
/// made. Their root may have moved on already, if they imported before.
pub fn find(home: &Home, seed: &Seed, journal: &Id) -> Result<ImportFound, DaemonError> {
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let store = open_store(home, journal)?;
    let settings = store.state().current();
    let (identity, state) = identities
        .iter()
        .find(|(id, state)| {
            settings.is_member(id) && root_number(seed, WEB_BRANCH, &state.root).is_some()
        })
        .ok_or(DaemonError::NotAMember)?;
    let devices = state
        .certs
        .iter()
        .filter(|record| record.revoked.is_none())
        .map(|record| ImportDevice {
            cert: record.id,
            key: record.cert.device_pub,
            label: record.cert.label.clone(),
            kind: record.cert.kind,
        })
        .collect();
    Ok(ImportFound {
        identity: *identity,
        devices,
    })
}

/// Take the identity on here. `keep` names the certs of devices to leave
/// on. Needs a home with no identity yet (SPEC §4.4).
pub fn import(
    home: &Home,
    seed: &Seed,
    journal: &Id,
    keep: &[Id],
    now: u64,
) -> Result<MyIdentity, DaemonError> {
    if me::has_any(home)? {
        return Err(DaemonError::HasIdentities);
    }
    let found = find(home, seed, journal)?;
    let mine = me::adopt(home, WEB_BRANCH, found.identity)?;
    rotate(home, seed, &mine)?;
    let cert = IdentityFacts::DeviceCert(DeviceCert {
        device_pub: mine.device.public_key(),
        kind: DeviceKind::App,
        label: "device 1".to_string(),
        journals: JournalScope::All,
        actions: APP_ACTIONS.to_vec(),
        expires: now.saturating_add(YEAR_MS),
    });
    add_to_log(home, seed, &mine, &cert)?;
    let store = open_store(home, journal)?;
    for device in found.devices.iter().filter(|d| !keep.contains(&d.cert)) {
        let cut = last_entries(&store, &mine.id, &device.key);
        turn_off(home, seed, &mine, &device.key, cut)?;
    }
    become_member(home, journal, mine.branch)?;
    Ok(mine)
}

/// The followed journal becomes one we are in, as this branch.
fn become_member(home: &Home, journal: &Id, branch: u32) -> Result<(), DaemonError> {
    let folder = folder_for(home, journal);
    fs::write(folder.join("me"), branch.to_string())?;
    let mark = folder.join(follow::MARK);
    if mark.exists() {
        fs::remove_file(mark)?;
    }
    Ok(())
}

fn open_store(home: &Home, journal: &Id) -> Result<JournalStore, DaemonError> {
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let folder = folder_for(home, journal);
    Ok(JournalStore::open(
        &folder,
        journal,
        &identities,
        &BTreeSet::new(),
    )?)
}
