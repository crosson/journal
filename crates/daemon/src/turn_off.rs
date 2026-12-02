//! Turning off one of your devices (SPEC §4.5): `id.device_revoke` for each
//! of its certs. Its cut is the device's last entry in each journal, so what
//! it wrote before stays, and anything it signs later is void.

use journal_core::identity::{IdentityFacts, JournalScope};
use journal_core::{Id, PublicKey, Seed};
use journal_store::JournalStore;

use crate::devices::{add_to_log, read_log};
use crate::error::DaemonError;
use crate::home::Home;
use crate::me::MyIdentity;

/// The device a cert is for, and the journals its certs cover. None for
/// "all journals".
pub struct DeviceToTurnOff {
    pub key: PublicKey,
    pub journals: Option<Vec<Id>>,
}

/// Find the device behind one of your certs. Refuses this computer.
pub fn device_of(home: &Home, me: &MyIdentity, cert: &Id) -> Result<DeviceToTurnOff, DaemonError> {
    let (_, state) = read_log(home, me)?;
    let record = state
        .certs
        .iter()
        .find(|r| r.id == *cert)
        .ok_or(DaemonError::NoSuchDevice)?;
    let key = record.cert.device_pub;
    if key == me.device.public_key() {
        return Err(DaemonError::CantTurnOffThisDevice);
    }
    let mut journals = Some(Vec::new());
    for record in state.certs.iter().filter(|r| r.cert.device_pub == key) {
        match (&record.cert.journals, &mut journals) {
            (JournalScope::Only(ids), Some(list)) => list.extend(ids),
            _ => journals = None,
        }
    }
    Ok(DeviceToTurnOff { key, journals })
}

/// The device's last entries here: its highest `seq`. Each entry points to
/// the one before it, so the rest are in their past (SPEC §9.2).
pub fn last_entries(store: &JournalStore, me: &Id, key: &PublicKey) -> Vec<Id> {
    let journal = store.id();
    let mut best: Option<u64> = None;
    let mut found = Vec::new();
    for entry in store.placed() {
        let own = entry.id == journal || entry.envelope.log == Some(journal);
        if !own || entry.envelope.author != Some(*me) || entry.envelope.signer != *key {
            continue;
        }
        let seq = entry.envelope.seq;
        if best.is_none_or(|b| seq > b) {
            best = Some(seq);
            found.clear();
        }
        if best == Some(seq) {
            found.push(entry.id);
        }
    }
    found
}

/// Revoke every live cert for `key` with this cut. Returns the new entries.
pub fn turn_off(
    home: &Home,
    seed: &Seed,
    me: &MyIdentity,
    key: &PublicKey,
    mut cut: Vec<Id>,
) -> Result<Vec<Id>, DaemonError> {
    if *key == me.device.public_key() {
        return Err(DaemonError::CantTurnOffThisDevice);
    }
    cut.sort();
    cut.dedup();
    let (_, state) = read_log(home, me)?;
    let live: Vec<Id> = state
        .certs
        .iter()
        .filter(|r| r.cert.device_pub == *key && r.revoked.is_none())
        .map(|r| r.id)
        .collect();
    if live.is_empty() {
        return Err(DaemonError::NoSuchDevice);
    }
    let mut made = Vec::new();
    for cert in live {
        let facts = IdentityFacts::DeviceRevoke {
            cert,
            cut: cut.clone(),
        };
        made.push(add_to_log(home, seed, me, &facts)?);
    }
    Ok(made)
}
