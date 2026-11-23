//! Your own identities. Each comes from its own branch of your seed, so
//! they can't be linked (SPEC §4.9).
//!
//! ```text
//! me/<branch>/identity   the identity ID, as hex
//! me/<branch>/device     this machine's device key, as hex (private)
//! ```

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use journal_core::identity::{Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope};
use journal_core::{Id, PublicKey, SecretKey, Seed, SignedEnvelope, next_root_hash, root_key};
use journal_store::IdentityStore;

use crate::error::DaemonError;
use crate::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::sign::{Draft, now_ms, random_32, sign_draft};

/// One year, in milliseconds: the default app cert expiry (SPEC §4.4).
const YEAR_MS: u64 = 365 * 24 * 60 * 60 * 1000;

const APP_ACTIONS: [Action; 7] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
    Action::Moderate,
];

/// One of your identities and this machine's key for it.
pub struct MyIdentity {
    pub branch: u32,
    pub id: Id,
    pub device: SecretKey,
}

/// Your identities, oldest branch first. A branch left half made by a
/// crash is skipped here, but never reused.
pub fn list(home: &Home) -> Result<Vec<MyIdentity>, DaemonError> {
    let mut found = Vec::new();
    for branch in branches(home)? {
        if branch_dir(home, branch).join("identity").exists() {
            found.push(load(home, branch)?);
        }
    }
    Ok(found)
}

/// Make a fresh identity on the next unused seed branch: an inception and
/// a cert for a new random device key. Its log goes in the shared folder.
pub fn new_identity(home: &Home, seed: &Seed) -> Result<MyIdentity, DaemonError> {
    let branch = branches(home)?.last().map_or(0, |b| b + 1);
    let folder = branch_dir(home, branch);
    // `create_dir` (not `_all`) fails if the branch is taken: never reuse one.
    fs::create_dir(&folder)?;
    let device_bytes = random_32()?;
    let device = SecretKey::from_bytes(&device_bytes);
    let root = root_key(seed, branch, 0);
    let next = root_key(seed, branch, 1).public_key();
    let log = sign_identity(&root, &next, &device)?;
    let id = log[0].id;
    write_private(folder.join("device"), &to_hex(&device_bytes))?;
    write_private(folder.join("identity"), &id_to_hex(&id))?;
    let store = IdentityStore::open(&home.identities_dir())?;
    for entry in &log {
        store.add(entry)?;
    }
    Ok(MyIdentity { branch, id, device })
}

/// A new identity's log: its inception, then a one-year app cert for
/// `device`. The identity's ID is the first entry's ID.
pub fn sign_identity(
    root: &SecretKey,
    next_root: &PublicKey,
    device: &SecretKey,
) -> Result<Vec<SignedEnvelope>, DaemonError> {
    let inception = IdentityFacts::Inception {
        root_pub: root.public_key(),
        next_root_hash: next_root_hash(next_root),
    };
    let first = sign_draft(identity_draft(&inception, None, None, 0, 0), root)?.entry;
    let id = first.id;
    let cert = IdentityFacts::DeviceCert(DeviceCert {
        device_pub: device.public_key(),
        kind: DeviceKind::App,
        label: "device 1".to_string(),
        journals: JournalScope::All,
        actions: APP_ACTIONS.to_vec(),
        expires: now_ms().saturating_add(YEAR_MS),
    });
    let draft = identity_draft(&cert, Some(id), Some(first.id), 1, first.envelope.ts);
    let second = sign_draft(draft, root)?.entry;
    Ok(vec![first, second])
}

fn identity_draft(
    facts: &IdentityFacts,
    identity: Option<Id>,
    prev: Option<Id>,
    seq: u64,
    not_before: u64,
) -> Draft {
    Draft {
        log: identity,
        author: identity,
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq,
        prev,
        parents: prev.into_iter().collect(),
        words: None,
        not_before,
        time: None,
    }
}

fn load(home: &Home, branch: u32) -> Result<MyIdentity, DaemonError> {
    let folder = branch_dir(home, branch);
    let id_text = fs::read_to_string(folder.join("identity"))?;
    let id = id_from_hex(&id_text).ok_or(DaemonError::BadMeFile(branch))?;
    let device_text = fs::read_to_string(folder.join("device"))?;
    let device_bytes: [u8; 32] = from_hex(&device_text)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(DaemonError::BadMeFile(branch))?;
    Ok(MyIdentity {
        branch,
        id,
        device: SecretKey::from_bytes(&device_bytes),
    })
}

/// The branch numbers in use, sorted. Other names in `me/` are ignored.
fn branches(home: &Home) -> Result<Vec<u32>, DaemonError> {
    let mut found = Vec::new();
    for item in fs::read_dir(home.me_dir())? {
        if let Some(branch) = item?.file_name().to_str().and_then(|n| n.parse().ok()) {
            found.push(branch);
        }
    }
    found.sort();
    Ok(found)
}

fn branch_dir(home: &Home, branch: u32) -> PathBuf {
    home.me_dir().join(branch.to_string())
}

fn write_private(path: PathBuf, text: &str) -> Result<(), DaemonError> {
    let mut file = create_private_file(&path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(())
}
