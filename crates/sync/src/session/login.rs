//! Logging in to a private journal (SPEC §14.7). Each side signs the
//! other's nonce, its own, and both node IDs, and shows its identity log.

use std::time::{SystemTime, UNIX_EPOCH};

use journal_core::identity::{Action, check_device};
use journal_core::journal::JournalFacts;
use journal_core::{Challenge, Id, PublicKey, Signature, SignedEnvelope, open_envelope};
use journal_store::Verdict;

use super::fetch::load_newer_logs;
use super::fetch::{MAX_LOG_ENTRIES, belongs_to};
use super::{Local, Misbehavior, Nodes, SessionError};
use crate::wire::{Message, NONCE_LEN};

/// Every action: holding any one of them lets a device log in, `sync` too.
const ANY_ACTION: [Action; 8] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
    Action::Moderate,
    Action::Sync,
];

/// Who we are, to log in to private journals.
pub struct Me {
    pub identity: Id,
    pub device: journal_core::SecretKey,
}

/// What a peer's `AUTH` holds.
pub(super) struct Auth<'a> {
    pub nonce: &'a [u8; NONCE_LEN],
    pub device: &'a PublicKey,
    pub sig: &'a Signature,
    pub identity: &'a Id,
    pub log: &'a [Vec<u8>],
    pub admit: Option<&'a [u8]>,
}

pub fn new_nonce() -> Result<[u8; NONCE_LEN], SessionError> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| SessionError::NoRandomness)?;
    Ok(nonce)
}

/// Our answer to their nonce. None if we have no identity to log in with.
pub(super) fn our_auth(
    local: &Local,
    nodes: &Nodes,
    their_nonce: &[u8; NONCE_LEN],
    own_nonce: &[u8; NONCE_LEN],
) -> Result<Option<Message>, SessionError> {
    let Some(me) = &local.me else {
        return Ok(None);
    };
    let log = local.identity_store.entries(&me.identity)?;
    let admit = our_admit(local, &me.identity);
    let journal = local.store.id();
    let nonces = (their_nonce, own_nonce);
    Ok(Some(make_auth(&journal, nodes, nonces, me, &log, admit)))
}

/// A login answer, from parts alone: needs no copy of the journal, so a
/// new member can log in before they hold it (SPEC §6.6).
pub fn make_auth(
    journal: &Id,
    nodes: &Nodes,
    (their_nonce, own_nonce): (&[u8; NONCE_LEN], &[u8; NONCE_LEN]),
    me: &Me,
    log: &[SignedEnvelope],
    admit: Option<Vec<u8>>,
) -> Message {
    let sig = me.device.sign_challenge(&Challenge {
        journal,
        their_nonce,
        own_nonce,
        their_node: &nodes.theirs,
        own_node: &nodes.ours,
    });
    Message::Auth {
        nonce: *own_nonce,
        device: me.device.public_key(),
        sig,
        identity: me.identity,
        log: log
            .iter()
            .take(MAX_LOG_ENTRIES)
            .map(SignedEnvelope::to_bytes)
            .collect(),
        admit,
    }
}

/// Did they sign our nonce, on this connection? Only the signature: with
/// no copy of the journal, membership can't be checked yet.
pub fn signed_our_nonce(
    journal: &Id,
    nodes: &Nodes,
    our_nonce: &[u8; NONCE_LEN],
    their_nonce: &[u8; NONCE_LEN],
    device: &PublicKey,
    sig: &Signature,
) -> bool {
    let challenge = Challenge {
        journal,
        their_nonce: our_nonce,
        own_nonce: their_nonce,
        their_node: &nodes.ours,
        own_node: &nodes.theirs,
    };
    device.verify_challenge(&challenge, sig).is_ok()
}

/// Our newest `member.admit`, so a peer that hasn't seen it yet can.
fn our_admit(local: &Local, identity: &Id) -> Option<Vec<u8>> {
    local
        .store
        .placed()
        .iter()
        .chain(local.store.waiting())
        .filter(|e| e.envelope.author == Some(*identity))
        .filter(|e| e.envelope.entry_type == "member.admit")
        .max_by_key(|e| e.envelope.ts)
        .map(|e| e.to_bytes())
}

/// Check a peer's `AUTH`. Ok(true) if they are a member who may log in now.
/// A forged answer is misbehavior; not being a member is not.
pub(super) fn check_auth(
    local: &mut Local,
    nodes: &Nodes,
    our_nonce: &[u8; NONCE_LEN],
    auth: &Auth,
) -> Result<bool, SessionError> {
    let journal = local.store.id();
    let challenge = Challenge {
        journal: &journal,
        their_nonce: our_nonce,
        own_nonce: auth.nonce,
        their_node: &nodes.ours,
        own_node: &nodes.theirs,
    };
    auth.device
        .verify_challenge(&challenge, auth.sig)
        .map_err(|_| Misbehavior::Forged)?;
    take_their_log(local, auth.identity, auth.log)?;
    if let Some(admit) = auth.admit {
        take_their_admit(local, auth.identity, admit)?;
    }
    Ok(may_log_in(local, auth.identity, auth.device))
}

/// Merge their log with ours, so a revoke we know about still counts.
fn take_their_log(local: &mut Local, identity: &Id, log: &[Vec<u8>]) -> Result<(), SessionError> {
    if log.len() > MAX_LOG_ENTRIES {
        return Err(Misbehavior::LogTooLong.into());
    }
    let mut entries = Vec::with_capacity(log.len());
    for bytes in log {
        let entry = open_envelope(bytes).map_err(|_| Misbehavior::Forged)?;
        if !belongs_to(&entry, identity) {
            return Err(Misbehavior::NotInLog.into());
        }
        entries.push(entry);
    }
    local.identity_store.add_many(&entries)?;
    load_newer_logs(local)
}

/// A new member's own admit, checked like any synced entry first.
fn take_their_admit(local: &mut Local, identity: &Id, bytes: &[u8]) -> Result<(), SessionError> {
    let entry = open_envelope(bytes).map_err(|_| Misbehavior::Forged)?;
    let theirs = entry.envelope.author == Some(*identity);
    let is_admit = matches!(
        journal_core::journal::read_journal_facts(&entry.envelope),
        Ok(JournalFacts::MemberAdmit { .. })
    );
    if !theirs || !is_admit {
        return Err(Misbehavior::BadAdmit.into());
    }
    let batch = local.store.add_batch(&[entry], &[], &local.identities)?;
    // An invite revoked or used up while they were offline: not their fault.
    if matches!(batch.entries.first(), Some(Verdict::Refused(_))) {
        return Err(SessionError::AdmitRefused);
    }
    Ok(())
}

/// A current member, with a device their log certifies for this journal
/// right now: not expired by our clock, not revoked, and not retired. A
/// revoke or retire comes back as a cut, since old entries stay good; for a
/// login now, any cut means no.
pub(super) fn may_log_in(local: &Local, identity: &Id, device: &PublicKey) -> bool {
    let Some(state) = local.identities.get(identity) else {
        return false;
    };
    let journal = local.store.id();
    let device_ok = ANY_ACTION.iter().any(|action| {
        check_device(state, device, &journal, *action, now_ms())
            .is_ok_and(|p| p.revoked_cut.is_none() && p.retired_cut.is_none())
    });
    device_ok && is_member(local, identity)
}

pub(super) fn is_member(local: &Local, identity: &Id) -> bool {
    let state = local.store.state();
    state
        .settings_at(&state.everything())
        .member(identity)
        .is_some()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
