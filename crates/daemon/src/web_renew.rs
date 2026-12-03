//! A signed-up browser renews its 30-day `web` cert when you visit (SPEC
//! §4.4). The gateway seals the same cert with a new end; the browser's
//! root key signs it.

use journal_core::identity::{DeviceKind, IdentityFacts, LogStatus, build_identity};
use journal_core::{Id, PublicKey, open_envelope};
use journal_sync::session::Local;

use crate::devices::newest_cert;
use crate::error::DaemonError;
use crate::me::identity_draft;
use crate::pairing::WEB_CERT_MS;
use crate::sign::seal_draft;
use crate::web_write::Prepared;

/// A little leeway on the cert's end, for the time between prepare and
/// hand-in.
const CERT_SLACK_MS: u64 = 10 * 60 * 1000;

/// Seal a renewed cert for `device`. `last` is the end of the identity's
/// log as the browser knows it; the site's must end there too.
pub fn prepare(
    local: &Local,
    identity: &Id,
    device: &PublicKey,
    last: Id,
    now: u64,
) -> Result<Prepared, DaemonError> {
    let state = local
        .identities
        .get(identity)
        .ok_or(DaemonError::NotPaired)?;
    if matches!(state.status, LogStatus::Retired { .. }) {
        return Err(DaemonError::NotPaired);
    }
    let old = newest_cert(state, device)
        .filter(|record| record.revoked.is_none() && record.cert.kind == DeviceKind::Web)
        .ok_or(DaemonError::NotPaired)?;
    if state.head != last {
        let known = local
            .identity_store
            .entries(identity)?
            .iter()
            .any(|e| e.id == last);
        return Err(match known {
            true => DaemonError::OutOfStep,
            false => DaemonError::SiteBehind,
        });
    }
    let facts = IdentityFacts::DeviceCert(journal_core::identity::DeviceCert {
        expires: now.saturating_add(WEB_CERT_MS),
        ..old.cert.clone()
    });
    let draft = identity_draft(
        &facts,
        Some(*identity),
        Some(state.head),
        state.head_seq + 1,
        state.head_ts,
    );
    let sealed = seal_draft(draft, state.root)?;
    let envelope = sealed.envelope.encode().map_err(DaemonError::Entry)?;
    Ok(Prepared {
        id: Id::hash_of(&envelope),
        seq: sealed.envelope.seq,
        prev: sealed.envelope.prev,
        envelope,
        body: None,
    })
}

/// Take a signed renewal: only the same `web` cert with a new end, that
/// goes on the end of the log.
pub fn hand_in(local: &mut Local, signed: &[u8], now: u64) -> Result<(), DaemonError> {
    let entry = open_envelope(signed).map_err(DaemonError::Entry)?;
    let identity = entry.envelope.log.ok_or(DaemonError::NotForWeb)?;
    let state = local
        .identities
        .get(&identity)
        .ok_or(DaemonError::NotPaired)?;
    let Ok(IdentityFacts::DeviceCert(cert)) =
        journal_core::identity::read_identity_facts(&entry.envelope)
    else {
        return Err(DaemonError::NotForWeb);
    };
    let old = newest_cert(state, &cert.device_pub)
        .filter(|record| record.revoked.is_none() && record.cert.kind == DeviceKind::Web)
        .ok_or(DaemonError::NotPaired)?;
    let same = cert.kind == old.cert.kind
        && cert.label == old.cert.label
        && cert.journals == old.cert.journals
        && cert.actions == old.cert.actions
        && cert.expires <= now.saturating_add(WEB_CERT_MS + CERT_SLACK_MS);
    if !same {
        return Err(DaemonError::NotForWeb);
    }
    let mut log = local.identity_store.entries(&identity)?;
    // Handed in before, and the answer was lost: it is in already.
    if log.iter().any(|e| e.id == entry.id) {
        return Ok(());
    }
    log.push(entry.clone());
    let after = build_identity(&identity, &log).map_err(|_| DaemonError::NotForWeb)?;
    if after.head != entry.id {
        return Err(DaemonError::NotForWeb);
    }
    local.identity_store.add(&entry)?;
    local.identities = local.identity_store.load_all()?;
    local.store.recheck(&local.identities)?;
    Ok(())
}
