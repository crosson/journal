//! A person's profile words: their display name (the "nickname" of SPEC
//! §5.4) and bio. They are words in the body of an `id.profile` entry, so
//! they come apart from the log and must be checked here (SPEC §13.7).

use crate::body::Body;
use crate::fields::optional_text;
use crate::id::Id;
use crate::limits::{MAX_BIO_CHARS, MAX_DISPLAY_NAME_CHARS, MAX_PROFILE_BODY_BYTES};
use crate::registry::profile_words_key;
use crate::text::{check_line, check_multiline};

/// What a person says about themself. Not unique and not trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub display_name: Option<String>,
    pub bio: Option<String>,
}

/// Why a profile body was not taken in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileError {
    TooBig,
    /// Its hash is not the one the profile entry names.
    WrongHash,
    /// It doesn't decode, or its words break the rules.
    BadWords,
}

/// Check a profile body against the `body_hash` its entry names, then
/// read its words.
pub fn read_profile(bytes: &[u8], body_hash: &Id) -> Result<Profile, ProfileError> {
    if bytes.len() > MAX_PROFILE_BODY_BYTES {
        return Err(ProfileError::TooBig);
    }
    if Id::hash_of(bytes) != *body_hash {
        return Err(ProfileError::WrongHash);
    }
    let body = Body::decode(bytes).map_err(|_| ProfileError::BadWords)?;
    let words = &body.content;
    let text = |key: u64| optional_text(words, key).map_err(|_| ProfileError::BadWords);
    let display_name = text(profile_words_key::DISPLAY_NAME)?;
    let bio = text(profile_words_key::BIO)?;
    if let Some(name) = display_name {
        check_line(name, MAX_DISPLAY_NAME_CHARS).map_err(|_| ProfileError::BadWords)?;
    }
    if let Some(bio) = bio {
        check_multiline(bio, MAX_BIO_CHARS).map_err(|_| ProfileError::BadWords)?;
    }
    Ok(Profile {
        display_name: display_name.map(str::to_string),
        bio: bio.map(str::to_string),
    })
}
