//! Profile words kept next to each identity log: the body of that
//! identity's latest `id.profile`, and nothing older (SPEC §13.7).
//!
//! ```text
//! identities/<identity>.jrnl      the log
//! identities/<identity>.profile   the latest profile's body
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::PathBuf;

use journal_core::identity::{Profile, build_identity, read_profile};
use journal_core::limits::MAX_PROFILE_BODY_BYTES;
use journal_core::{Id, SignedEnvelope};

use crate::error::StoreError;
use crate::hex::id_to_hex;
use crate::identity_store::IdentityStore;

/// What became of a profile body we were given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileTaken {
    /// It is the latest profile's body, and its words are fine.
    Kept,
    /// It belongs to an older profile in the log. Nothing to keep.
    Old,
    /// It is the latest profile's body, but its words break the rules.
    /// The person shows with no display name.
    BadWords,
    /// No profile in the log names it. An honest peer never sends this.
    NotInLog,
}

impl IdentityStore {
    /// Take in a profile body for this identity, if it is the one to keep.
    pub fn add_profile(&self, identity: &Id, bytes: &[u8]) -> Result<ProfileTaken, StoreError> {
        let entries = self.entries(identity)?;
        let hash = Id::hash_of(bytes);
        let named = entries
            .iter()
            .any(|e| is_profile(e) && e.envelope.body_hash == Some(hash));
        if !named {
            return Ok(ProfileTaken::NotInLog);
        }
        if latest_profile_hash(identity, &entries) != Some(hash) {
            return Ok(ProfileTaken::Old);
        }
        if read_profile(bytes, &hash).is_err() {
            return Ok(ProfileTaken::BadWords);
        }
        let temp = self
            .dir
            .join(format!("{}.profile.new", id_to_hex(identity)));
        fs::write(&temp, bytes)?;
        fs::rename(&temp, self.profile_path(identity))?;
        Ok(ProfileTaken::Kept)
    }

    /// The latest profile's body, to send to a peer. None if we don't hold
    /// it; a body for an older profile is thrown away.
    pub fn profile_body(&self, identity: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        let Some(bytes) = self.read_profile_file(identity)? else {
            return Ok(None);
        };
        let latest = latest_profile_hash(identity, &self.entries(identity)?);
        if latest != Some(Id::hash_of(&bytes)) {
            fs::remove_file(self.profile_path(identity))?;
            return Ok(None);
        }
        Ok(Some(bytes))
    }

    /// What this person says about themself, if we hold their latest
    /// profile's words.
    pub fn profile(&self, identity: &Id) -> Result<Option<Profile>, StoreError> {
        let Some(bytes) = self.profile_body(identity)? else {
            return Ok(None);
        };
        Ok(read_profile(&bytes, &Id::hash_of(&bytes)).ok())
    }

    /// Every profile we hold, by identity.
    pub fn profiles(&self) -> Result<BTreeMap<Id, Profile>, StoreError> {
        let mut found = BTreeMap::new();
        for identity in self.identities()? {
            if let Some(profile) = self.profile(&identity)? {
                found.insert(identity, profile);
            }
        }
        Ok(found)
    }

    fn profile_path(&self, identity: &Id) -> PathBuf {
        self.dir.join(format!("{}.profile", id_to_hex(identity)))
    }

    /// The file's bytes, or None if there is none or it is too big.
    fn read_profile_file(&self, identity: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        let file = match fs::File::open(self.profile_path(identity)) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let limit = u64::try_from(MAX_PROFILE_BODY_BYTES).unwrap_or(u64::MAX);
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_PROFILE_BODY_BYTES {
            return Ok(None);
        }
        Ok(Some(bytes))
    }
}

fn is_profile(entry: &SignedEnvelope) -> bool {
    entry.envelope.entry_type == journal_core::registry::ID_PROFILE
}

/// The body hash the log's latest profile names, as the checked log sees it.
fn latest_profile_hash(identity: &Id, entries: &[SignedEnvelope]) -> Option<Id> {
    let state = build_identity(identity, entries).ok()?;
    let latest = state.profile?;
    entries.iter().find(|e| e.id == latest)?.envelope.body_hash
}
