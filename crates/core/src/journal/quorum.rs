//! Admin quorum (SPEC §6.9): more than half of the current admins agree, each
//! by signing with one of their app devices. The author counts as one.

use crate::cbor::{self, Value};
use crate::error::JournalError;
use crate::id::Id;
use crate::identity::{Action, check_device};
use crate::journal::device::Identities;
use crate::journal::past::Past;
use crate::journal::proposals::is_cancelled;
use crate::journal::role_facts::Quorum;
use crate::journal::settings::Settings;
use crate::journal::state::JournalState;
use crate::registry::{
    JOURNAL_ARCHIVE, ROLE_GRANT, ROLE_REVOKE, journal_archive_key, role_grant_key, role_revoke_key,
};
use crate::signed::SignedEnvelope;

/// The hash approvals sign: the facts exactly as signed, with `approvals`
/// left out. None for types that take no quorum.
pub fn quorum_digest(entry_type: &str, facts: &Value) -> Option<Id> {
    let approvals_key = match entry_type {
        ROLE_GRANT => role_grant_key::APPROVALS,
        ROLE_REVOKE => role_revoke_key::APPROVALS,
        JOURNAL_ARCHIVE => journal_archive_key::APPROVALS,
        _ => return None,
    };
    let Value::Map(pairs) = facts else {
        return None;
    };
    let kept = pairs
        .iter()
        .filter(|(key, _)| *key != Value::Uint(approvals_key))
        .cloned()
        .collect();
    let bytes = cbor::encode(&Value::Map(kept)).ok()?;
    Some(Id::hash_of(&bytes))
}

/// Check a quorum action's approvals, as the entry's past saw the admins.
pub fn check_quorum(
    state: &JournalState,
    settings: &Settings,
    identities: &Identities,
    past: &Past,
    entry: &SignedEnvelope,
    quorum: &Quorum,
) -> Result<(), JournalError> {
    let author = entry.envelope.author.ok_or(JournalError::NotAdmin)?;
    if !settings.is_admin(&author) {
        return Err(JournalError::NotAdmin);
    }
    let entry_type = entry.envelope.entry_type.as_str();
    let digest =
        quorum_digest(entry_type, &entry.envelope.facts).ok_or(JournalError::BadApprovals)?;
    let replayed = state
        .quorum_digests
        .iter()
        .any(|(id, earlier)| *earlier == digest && state.in_past(past, id));
    if replayed {
        return Err(JournalError::Replayed);
    }
    if is_cancelled(state, past, &digest) {
        return Err(JournalError::ProposalCancelled);
    }
    let mut agreed = 1;
    for approval in &quorum.approvals {
        // Only other current admins count, each once (approvals have no repeats).
        if approval.admin == author || !settings.is_admin(&approval.admin) {
            continue;
        }
        let Some(identity) = identities.get(&approval.admin) else {
            return Err(JournalError::ApproverIdentityMissing);
        };
        let device_ok = check_device(
            identity,
            &approval.signer,
            &state.id,
            Action::Moderate,
            entry.envelope.ts,
        )
        .is_ok();
        let sig_ok = approval
            .signer
            .verify_approval(&state.id, entry_type, &digest, &approval.sig)
            .is_ok();
        if device_ok && sig_ok {
            agreed += 1;
        }
    }
    match agreed * 2 > settings.admins.len() {
        true => Ok(()),
        false => Err(JournalError::NotEnoughApprovals),
    }
}
