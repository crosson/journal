//! Your devices in one identity's log, and renewing their certs before
//! they expire (SPEC §4.4: app certs last a year and renew).

use journal_core::identity::{
    CertRecord, DeviceCert, IdentityFacts, IdentityState, build_identity,
};
use journal_core::{Id, PublicKey, Seed, SignedEnvelope};
use journal_store::IdentityStore;
use serde::Serialize;

use crate::error::DaemonError;
use crate::home::Home;
use crate::json;
use crate::me::{self, MyIdentity, YEAR_MS, current_root, identity_draft};
use crate::pairing;
use crate::sign::sign_draft;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A cert this close to expiring is renewed when you type your passphrase.
pub const RENEW_WITHIN_MS: u64 = 60 * DAY_MS;

/// The app warns you this close to expiring.
pub const WARN_WITHIN_MS: u64 = 30 * DAY_MS;

/// One device, as its newest cert describes it.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceItem {
    #[serde(serialize_with = "json::id")]
    pub cert: Id,
    pub label: String,
    pub kind: &'static str,
    /// When its first cert was made: a claimed time.
    pub since: u64,
    pub expires: u64,
    pub revoked: bool,
    /// The device you are using now.
    pub this_device: bool,
    /// For a browser paired here: the site its pair code named.
    pub site: Option<String>,
}

/// Every device in this identity's log, this one first.
pub fn devices(home: &Home, me: &MyIdentity) -> Result<Vec<DeviceItem>, DaemonError> {
    let (log, state) = read_log(home, me)?;
    let mine = me.device.public_key();
    let mut keys: Vec<PublicKey> = Vec::new();
    for record in &state.certs {
        if !keys.contains(&record.cert.device_pub) {
            keys.push(record.cert.device_pub);
        }
    }
    let mut found: Vec<DeviceItem> = Vec::new();
    for key in &keys {
        if let Some(mut item) = device_item(&log, &state, key, *key == mine) {
            item.site = pairing::site_of(home, key)?;
            found.push(item);
        }
    }
    found.sort_by_key(|item| !item.this_device);
    Ok(found)
}

/// When this device's cert here expires, if it is good and not revoked.
pub fn expires(home: &Home, me: &MyIdentity) -> Result<Option<u64>, DaemonError> {
    let (_, state) = read_log(home, me)?;
    Ok(newest_cert(&state, &me.device.public_key())
        .filter(|record| record.revoked.is_none())
        .map(|record| record.cert.expires))
}

/// Give this device a fresh one-year cert, like the one it has.
pub fn renew(home: &Home, seed: &Seed, me: &MyIdentity, now: u64) -> Result<Id, DaemonError> {
    let (_, state) = read_log(home, me)?;
    let old = newest_cert(&state, &me.device.public_key())
        .filter(|record| record.revoked.is_none())
        .ok_or(DaemonError::BadMeFile(me.branch))?;
    let facts = IdentityFacts::DeviceCert(DeviceCert {
        expires: now.saturating_add(YEAR_MS),
        ..old.cert.clone()
    });
    add_to_log(home, seed, me, &facts)
}

/// Sign `facts` with your current root and add them to the end of your log.
pub fn add_to_log(
    home: &Home,
    seed: &Seed,
    me: &MyIdentity,
    facts: &IdentityFacts,
) -> Result<Id, DaemonError> {
    let (log, state) = read_log(home, me)?;
    let root =
        current_root(seed, me.branch, &state.root).ok_or(DaemonError::BadMeFile(me.branch))?;
    let head = log
        .iter()
        .find(|e| e.id == state.head)
        .ok_or(DaemonError::BadMeFile(me.branch))?;
    let draft = identity_draft(
        facts,
        Some(me.id),
        Some(head.id),
        state.head_seq.saturating_add(1),
        head.envelope.ts,
    );
    let entry = sign_draft(draft, &root)?.entry;
    IdentityStore::open(&home.identities_dir())?.add(&entry)?;
    Ok(entry.id)
}

/// Renew every one of your certs that expires within `RENEW_WITHIN_MS`.
/// Returns the identities renewed.
pub fn renew_due(home: &Home, seed: &Seed, now: u64) -> Result<Vec<Id>, DaemonError> {
    let mut renewed = Vec::new();
    for me in me::list(home)? {
        let due = expires(home, &me)?.is_some_and(|when| is_due(when, now));
        if due {
            renew(home, seed, &me, now)?;
            renewed.push(me.id);
        }
    }
    Ok(renewed)
}

pub fn is_due(expires: u64, now: u64) -> bool {
    expires <= now.saturating_add(RENEW_WITHIN_MS)
}

pub fn read_log(
    home: &Home,
    me: &MyIdentity,
) -> Result<(Vec<SignedEnvelope>, IdentityState), DaemonError> {
    let log = IdentityStore::open(&home.identities_dir())?.entries(&me.id)?;
    let state = build_identity(&me.id, &log).map_err(|_| DaemonError::BadMeFile(me.branch))?;
    Ok((log, state))
}

/// The cert for this key that lasts longest.
pub fn newest_cert<'a>(state: &'a IdentityState, key: &PublicKey) -> Option<&'a CertRecord> {
    state
        .certs
        .iter()
        .filter(|record| record.cert.device_pub == *key)
        .max_by_key(|record| record.cert.expires)
}

fn device_item(
    log: &[SignedEnvelope],
    state: &IdentityState,
    key: &PublicKey,
    this_device: bool,
) -> Option<DeviceItem> {
    let newest = newest_cert(state, key)?;
    let first = state.certs.iter().find(|r| r.cert.device_pub == *key)?;
    let since = log
        .iter()
        .find(|e| e.id == first.id)
        .map_or(0, |e| e.envelope.ts);
    Some(DeviceItem {
        cert: newest.id,
        label: newest.cert.label.clone(),
        kind: newest.cert.kind.name(),
        since,
        expires: newest.cert.expires,
        revoked: newest.revoked.is_some(),
        this_device,
        site: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_within_sixty_days() {
        let now = 1_000 * DAY_MS;
        assert!(is_due(now + 59 * DAY_MS, now));
        assert!(is_due(now + 60 * DAY_MS, now));
        assert!(!is_due(now + 61 * DAY_MS, now));
        assert!(is_due(now - DAY_MS, now), "already expired");
    }
}
