//! Signing up on the web (SPEC §4.4): a new identity and its 30-day `web`
//! cert, then its join. The join comes second because an invite's
//! signature names the new identity. The gateway seals them; the browser
//! signs the first two with its root key and the join with its device
//! key. Nothing is kept until all three check out.

use journal_core::identity::{
    DeviceCert, DeviceKind, IdentityFacts, JournalScope, build_identity, read_identity_facts,
};
use journal_core::journal::{Admission, InviteProof, JournalFacts, read_journal_facts};
use journal_core::{Id, PublicKey, SignedEnvelope, open_envelope};
use journal_store::Verdict;
use journal_sync::session::Local;

use crate::error::DaemonError;
use crate::me::identity_draft;
use crate::pairing::{WEB_ACTIONS, WEB_CERT_MS};
use crate::sign::{Draft, seal_draft};
use crate::web_write::{HandedIn, Prepared, shown_or_held};
use crate::write::{draft_for, last_entry_by};

/// The browser's public keys.
pub struct SignupKeys {
    pub root: PublicKey,
    /// The hash of root key 1, worked out in the browser.
    pub next_root_hash: Id,
    pub device: PublicKey,
}

/// The new identity's first two entries, to sign in order. Its ID is the
/// inception's.
#[derive(Debug)]
pub struct SignupPrepared {
    pub inception: Prepared,
    pub cert: Prepared,
}

/// The three entries, each signed: the envelope, then its signature.
pub struct SignupSigned {
    pub inception: Vec<u8>,
    pub cert: Vec<u8>,
    pub admit: Vec<u8>,
}

/// A little leeway on the cert's end, for the time between prepare and
/// hand-in.
const CERT_SLACK_MS: u64 = 10 * 60 * 1000;

pub fn prepare(local: &Local, keys: &SignupKeys, now: u64) -> Result<SignupPrepared, DaemonError> {
    check_new(local, keys)?;
    let inception = IdentityFacts::Inception {
        root_pub: keys.root,
        next_root_hash: keys.next_root_hash,
    };
    let (first, ts) = seal(identity_draft(&inception, None, None, 0, 0), keys.root)?;
    let identity = first.id;
    let cert = IdentityFacts::DeviceCert(web_cert(keys.device, now));
    let (second, _) = seal(
        identity_draft(&cert, Some(identity), Some(identity), 1, ts),
        keys.root,
    )?;
    Ok(SignupPrepared {
        inception: first,
        cert: second,
    })
}

/// Seal the join for `identity`, with an invite's proof if it has one.
/// The identity may be new, so its log isn't needed here.
pub fn prepare_admit(
    local: &Local,
    identity: &Id,
    device: &PublicKey,
    invite: Option<InviteProof>,
) -> Result<Prepared, DaemonError> {
    check_join(local, identity, invite.as_ref())?;
    let admit = JournalFacts::MemberAdmit { invite };
    let draft = draft_for(&local.store, *identity, device, &admit, None, None);
    Ok(seal(draft, *device)?.0)
}

/// Without an invite, the journal must let anyone join. With one, the
/// invite must be here and its signature must name this identity. The
/// journal's rules check again when the join goes in.
pub fn check_join(
    local: &Local,
    identity: &Id,
    invite: Option<&InviteProof>,
) -> Result<(), DaemonError> {
    let state = local.store.state();
    if state.current().is_member(identity) {
        return Err(DaemonError::AlreadyHere);
    }
    let Some(proof) = invite else {
        return check_open(local);
    };
    let facts = state.accepted.get(&proof.invite).map(|e| &e.facts);
    let Some(JournalFacts::InviteCreate { invite_pub, .. }) = facts else {
        return Err(DaemonError::NoSuchInvite);
    };
    invite_pub
        .verify_invite(&local.store.id(), identity, &proof.sig)
        .map_err(|_| DaemonError::NoSuchInvite)
}

/// A sign-up that was taken.
#[derive(Debug)]
pub struct SignedUp {
    pub identity: Id,
    /// The join entry, so it can be announced.
    pub admit: Id,
    pub went: HandedIn,
}

/// Check all three, then keep the identity's log and take the join.
pub fn hand_in(
    local: &mut Local,
    signed: &SignupSigned,
    now: u64,
) -> Result<SignedUp, DaemonError> {
    let inception = open_envelope(&signed.inception).map_err(DaemonError::Entry)?;
    let cert = open_envelope(&signed.cert).map_err(DaemonError::Entry)?;
    let admit = open_envelope(&signed.admit).map_err(DaemonError::Entry)?;
    let identity = inception.id;
    let Ok(IdentityFacts::Inception {
        root_pub,
        next_root_hash,
    }) = read_identity_facts(&inception.envelope)
    else {
        return Err(DaemonError::NotForWeb);
    };
    let keys = SignupKeys {
        root: root_pub,
        next_root_hash,
        device: admit.envelope.signer,
    };
    check_new(local, &keys)?;
    check_log(&identity, &inception, &cert, &admit, now)?;
    check_admit(local, &identity, &admit)?;
    local.identity_store.add_many(&[inception, cert])?;
    local.identities = local.identity_store.load_all()?;
    local.store.recheck(&local.identities)?;
    let id = admit.id;
    let batch = local.store.add_batch(&[admit], &[], &local.identities)?;
    match batch.entries.first() {
        Some(Verdict::Accepted | Verdict::Known) => Ok(SignedUp {
            identity,
            admit: id,
            went: shown_or_held(&local.store, &id),
        }),
        Some(Verdict::Refused(error)) => Err(DaemonError::Refused(*error)),
        Some(Verdict::Waiting | Verdict::PendingFull) => Err(DaemonError::SiteBehind),
        Some(Verdict::Void) | None => Err(DaemonError::NotAccepted),
    }
}

/// For now, only a journal anyone may join (SPEC §4.4).
fn check_open(local: &Local) -> Result<(), DaemonError> {
    match local.store.state().current().knobs.admission {
        Admission::Open => Ok(()),
        _ => Err(DaemonError::NeedsInvite),
    }
}

/// The keys must be new here: an identity's ID holds its start time, so
/// the same seed signing up twice would make a second one.
fn check_new(local: &Local, keys: &SignupKeys) -> Result<(), DaemonError> {
    let known = local.identities.values().any(|state| {
        state.root == keys.root
            || state.next_root_hash == keys.next_root_hash
            || state.certs.iter().any(|c| c.cert.device_pub == keys.device)
    });
    let journal = local.store.id();
    let used = last_entry_by(local.store.placed(), &keys.device, &journal).is_some();
    match known || used {
        true => Err(DaemonError::AlreadyHere),
        false => Ok(()),
    }
}

fn web_cert(device: PublicKey, now: u64) -> DeviceCert {
    DeviceCert {
        device_pub: device,
        kind: DeviceKind::Web,
        label: "web 1".to_string(),
        journals: JournalScope::All,
        actions: WEB_ACTIONS.to_vec(),
        expires: now.saturating_add(WEB_CERT_MS),
    }
}

/// The log must be a good inception, then exactly a `web` cert like ours
/// for the key that signs the join.
fn check_log(
    identity: &Id,
    inception: &SignedEnvelope,
    cert: &SignedEnvelope,
    admit: &SignedEnvelope,
    now: u64,
) -> Result<(), DaemonError> {
    let facts = read_identity_facts(&cert.envelope).map_err(|_| DaemonError::NotForWeb)?;
    let IdentityFacts::DeviceCert(found) = facts else {
        return Err(DaemonError::NotForWeb);
    };
    let wanted = web_cert(admit.envelope.signer, now);
    let fits = found.device_pub == wanted.device_pub
        && found.kind == wanted.kind
        && found.label == wanted.label
        && found.journals == wanted.journals
        && found.actions == wanted.actions
        && found.expires <= wanted.expires.saturating_add(CERT_SLACK_MS);
    if !fits || cert.envelope.log != Some(*identity) {
        return Err(DaemonError::NotForWeb);
    }
    let log = [inception.clone(), cert.clone()];
    let state = build_identity(identity, &log).map_err(|_| DaemonError::NotForWeb)?;
    if state.certs.len() != 1 {
        return Err(DaemonError::NotForWeb);
    }
    Ok(())
}

/// A join into this journal, by the new identity, with no body.
fn check_admit(local: &Local, identity: &Id, admit: &SignedEnvelope) -> Result<(), DaemonError> {
    let facts = read_journal_facts(&admit.envelope).map_err(DaemonError::Refused)?;
    let JournalFacts::MemberAdmit { invite } = facts else {
        return Err(DaemonError::NotForWeb);
    };
    let right = admit.envelope.log == Some(local.store.id())
        && admit.envelope.author == Some(*identity)
        && admit.envelope.body_hash.is_none();
    if !right {
        return Err(DaemonError::NotForWeb);
    }
    check_join(local, identity, invite.as_ref())
}

/// The entry to sign, and its time: the next entry comes no earlier.
fn seal(draft: Draft, signer: PublicKey) -> Result<(Prepared, u64), DaemonError> {
    let sealed = seal_draft(draft, signer)?;
    let envelope = sealed.envelope.encode().map_err(DaemonError::Entry)?;
    let prepared = Prepared {
        id: Id::hash_of(&envelope),
        seq: sealed.envelope.seq,
        prev: sealed.envelope.prev,
        envelope,
        body: None,
    };
    Ok((prepared, sealed.envelope.ts))
}
