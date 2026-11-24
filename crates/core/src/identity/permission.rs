//! May this device sign this? (SPEC §4.4, §4.5)

use crate::error::IdentityError;
use crate::id::Id;
use crate::identity::cert::Action;
use crate::identity::state::{CertRecord, IdentityState, LogStatus};
use crate::keys::PublicKey;

/// A yes, plus any limits the journal must still check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    /// The cert that grants it.
    pub cert: Id,
    /// Set when every matching cert is revoked: the entry counts only if it is
    /// in the causal past of one of these entries (SPEC §4.5).
    pub revoked_cut: Option<Vec<Id>>,
    /// Set when the identity is retired. Same rule.
    pub retired_cut: Option<Vec<Id>>,
}

/// Check that `device` holds a cert from this identity that allows `action`
/// in `journal` at claimed time `ts`.
pub fn check_device(
    state: &IdentityState,
    device: &PublicKey,
    journal: &Id,
    action: Action,
    ts: u64,
) -> Result<Permission, IdentityError> {
    let mine: Vec<&CertRecord> = state
        .certs
        .iter()
        .filter(|record| record.cert.device_pub == *device)
        .collect();
    if mine.is_empty() {
        return Err(IdentityError::NoCertForDevice);
    }
    let matching: Vec<&CertRecord> = mine
        .iter()
        .copied()
        .filter(|record| allows(record, journal, action, ts))
        .collect();
    let Some(first) = matching.first() else {
        return Err(why_not(&mine, journal, action));
    };
    let unrevoked = matching.iter().find(|record| record.revoked.is_none());
    let (cert, revoked_cut) = match unrevoked {
        Some(record) => (record.id, None),
        None => (first.id, Some(joined_cuts(&matching))),
    };
    let retired_cut = match &state.status {
        LogStatus::Retired { cut } => Some(cut.clone()),
        _ => None,
    };
    Ok(Permission {
        cert,
        revoked_cut,
        retired_cut,
    })
}

fn allows(record: &CertRecord, journal: &Id, action: Action, ts: u64) -> bool {
    let cert = &record.cert;
    cert.kind.allows(action) && cert.covers(journal, action) && ts < cert.expires
}

/// Pick the clearest reason none of the device's certs fit.
fn why_not(mine: &[&CertRecord], journal: &Id, action: Action) -> IdentityError {
    if !mine.iter().any(|r| r.cert.actions.contains(&action)) {
        return IdentityError::ActionNotGranted;
    }
    if !mine.iter().any(|r| r.cert.covers(journal, action)) {
        return IdentityError::JournalNotCovered;
    }
    IdentityError::CertExpired
}

/// An entry before any revoked cert's cut is fine, so the cuts join together.
fn joined_cuts(records: &[&CertRecord]) -> Vec<Id> {
    let mut ids: Vec<Id> = records
        .iter()
        .filter_map(|record| record.revoked.as_ref())
        .flatten()
        .copied()
        .collect();
    ids.sort();
    ids.dedup();
    ids
}
