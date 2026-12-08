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

use journal_core::cbor::Value;
use journal_core::identity::{
    Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope, build_identity, read_profile,
};
use journal_core::registry::profile_words_key;
use journal_core::{
    Id, PublicKey, SecretKey, Seed, SignedEnvelope, Zeroizing, next_root_hash, root_key,
};
use journal_store::IdentityStore;

use crate::error::DaemonError;
use crate::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::sign::{Draft, now_ms, random_32, sign_draft};

/// One year, in milliseconds: the default app cert expiry (SPEC §4.4).
pub(crate) const YEAR_MS: u64 = 365 * 24 * 60 * 60 * 1000;

/// How far along your seed we look for your current root key.
const MAX_ROTATIONS: u32 = 1024;

pub(crate) const APP_ACTIONS: [Action; 7] = [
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
    let device_bytes = Zeroizing::new(random_32()?);
    let device = SecretKey::from_bytes(&device_bytes);
    let root = root_key(seed, branch, 0);
    let next = root_key(seed, branch, 1).public_key();
    let log = sign_identity(&root, &next, &device)?;
    let id = log[0].id;
    write_private(
        folder.join("device"),
        &Zeroizing::new(to_hex(&*device_bytes)),
    )?;
    write_private(folder.join("identity"), &id_to_hex(&id))?;
    let store = IdentityStore::open(&home.identities_dir())?;
    for entry in &log {
        store.add(entry)?;
    }
    Ok(MyIdentity { branch, id, device })
}

/// Take on an identity made elsewhere, such as in a browser, as `branch`,
/// with a new random device key here. Its log is in the shared folder
/// already; the caller gives this key a cert.
pub fn adopt(home: &Home, branch: u32, id: Id) -> Result<MyIdentity, DaemonError> {
    let folder = branch_dir(home, branch);
    // As in `new_identity`: never reuse a branch.
    fs::create_dir_all(home.me_dir())?;
    fs::create_dir(&folder)?;
    let device_bytes = Zeroizing::new(random_32()?);
    let device = SecretKey::from_bytes(&device_bytes);
    write_private(
        folder.join("device"),
        &Zeroizing::new(to_hex(&*device_bytes)),
    )?;
    write_private(folder.join("identity"), &id_to_hex(&id))?;
    Ok(MyIdentity { branch, id, device })
}

/// Does this home have any identity yet, even one half made?
pub fn has_any(home: &Home) -> Result<bool, DaemonError> {
    Ok(!branches(home)?.is_empty())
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

/// Set what you say about yourself: your display name, and maybe a bio
/// (SPEC §4.7, §13.2). It is signed with your current root key, so it
/// needs your seed. `None` leaves a word out.
pub fn set_profile(
    home: &Home,
    seed: &Seed,
    me: &MyIdentity,
    display_name: Option<&str>,
    bio: Option<&str>,
) -> Result<Id, DaemonError> {
    let store = IdentityStore::open(&home.identities_dir())?;
    let log = store.entries(&me.id)?;
    let state = build_identity(&me.id, &log).map_err(|_| DaemonError::BadMeFile(me.branch))?;
    let root =
        current_root(seed, me.branch, &state.root).ok_or(DaemonError::BadMeFile(me.branch))?;
    let head = log
        .iter()
        .find(|e| e.id == state.head)
        .ok_or(DaemonError::BadMeFile(me.branch))?;
    let (entry, body) = sign_profile(&root, &me.id, head, display_name, bio)?;
    store.add(&entry)?;
    store.add_profile(&me.id, &body)?;
    Ok(entry.id)
}

/// An `id.profile` entry after `head` in this identity's log, and its
/// body. The words are checked first, so a bad name never gets signed.
pub fn sign_profile(
    root: &SecretKey,
    identity: &Id,
    head: &SignedEnvelope,
    display_name: Option<&str>,
    bio: Option<&str>,
) -> Result<(SignedEnvelope, Vec<u8>), DaemonError> {
    let mut words = Vec::new();
    if let Some(name) = display_name {
        let name = Value::Text(name.trim().to_string());
        words.push((Value::Uint(profile_words_key::DISPLAY_NAME), name));
    }
    if let Some(bio) = bio {
        let bio = Value::Text(bio.to_string());
        words.push((Value::Uint(profile_words_key::BIO), bio));
    }
    let mut draft = identity_draft(
        &IdentityFacts::Profile,
        Some(*identity),
        Some(head.id),
        head.envelope.seq + 1,
        head.envelope.ts,
    );
    draft.words = Some(Value::Map(words));
    let signed = sign_draft(draft, root)?;
    let body = signed.body.ok_or(DaemonError::NotAccepted)?;
    read_profile(&body, &Id::hash_of(&body)).map_err(|_| DaemonError::BadProfile)?;
    Ok((signed.entry, body))
}

/// Your root key now: the first one from your seed whose public half the
/// log names. Each rotation moves one step along (SPEC §4.1).
pub(crate) fn current_root(seed: &Seed, branch: u32, root: &PublicKey) -> Option<SecretKey> {
    root_number(seed, branch, root).map(|n| root_key(seed, branch, n))
}

/// Which root key of this branch `root` is: 0 for the inception's.
pub(crate) fn root_number(seed: &Seed, branch: u32, root: &PublicKey) -> Option<u32> {
    (0..MAX_ROTATIONS).find(|n| root_key(seed, branch, *n).public_key() == *root)
}

pub(crate) fn identity_draft(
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
    let device_text = Zeroizing::new(fs::read_to_string(folder.join("device"))?);
    let decoded = Zeroizing::new(from_hex(&device_text).ok_or(DaemonError::BadMeFile(branch))?);
    let device_bytes: Zeroizing<[u8; 32]> = Zeroizing::new(
        decoded
            .as_slice()
            .try_into()
            .map_err(|_| DaemonError::BadMeFile(branch))?,
    );
    Ok(MyIdentity {
        branch,
        id,
        device: SecretKey::from_bytes(&device_bytes),
    })
}

/// Delete this computer's key for an identity. The empty branch folder
/// stays, so the branch is never used again (SPEC §12.2).
pub fn forget_key(home: &Home, branch: u32) -> Result<(), DaemonError> {
    let folder = branch_dir(home, branch);
    for file in ["device", "identity"] {
        match fs::remove_file(folder.join(file)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

/// The branch numbers in use, sorted. Other names in `me/` are ignored.
fn branches(home: &Home) -> Result<Vec<u32>, DaemonError> {
    let mut found = Vec::new();
    for item in fs::read_dir(home.me_dir())? {
        if let Some(branch) = item?.file_name().to_str().and_then(branch_from_name) {
            found.push(branch);
        }
    }
    found.sort();
    Ok(found)
}

/// A folder name as `branch_dir` writes it, so `+1` or `01` is not branch 1.
fn branch_from_name(name: &str) -> Option<u32> {
    let branch: u32 = name.parse().ok()?;
    (branch.to_string() == name).then_some(branch)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_have_one_form() {
        assert_eq!(branch_from_name("0"), Some(0));
        assert_eq!(branch_from_name("12"), Some(12));
        for name in ["+1", "01", "00", " 1", "1a", "", "-1"] {
            assert_eq!(branch_from_name(name), None, "{name:?}");
        }
    }
}
