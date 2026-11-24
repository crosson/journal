//! The seed phrase: 24 words that back up every key a person has (SPEC §4.1).

use bip39::{Language, Mnemonic};

use crate::error::SeedError;

pub const SEED_LEN: usize = 32;
pub const SEED_WORDS: usize = 24;

/// The master secret behind all of a person's keys. No Debug, so it can't end up in logs.
pub struct Seed([u8; SEED_LEN]);

impl Seed {
    /// Make a seed from 32 secret bytes. The caller supplies the randomness.
    pub fn from_bytes(bytes: [u8; SEED_LEN]) -> Seed {
        Seed(bytes)
    }

    /// The 24 words to write on paper, separated by single spaces.
    pub fn to_words(&self) -> String {
        match Mnemonic::from_entropy_in(Language::English, &self.0) {
            Ok(mnemonic) => mnemonic.to_string(),
            // 32 bytes is always a valid size, so this can't happen.
            Err(_) => String::new(),
        }
    }

    pub(crate) fn as_bytes(&self) -> &[u8; SEED_LEN] {
        &self.0
    }

    /// Read the 24 words back. Case and extra spaces don't matter.
    pub fn from_words(text: &str) -> Result<Seed, SeedError> {
        let text = text.to_lowercase();
        let count = text.split_whitespace().count();
        if count != SEED_WORDS {
            return Err(SeedError::WrongWordCount(count));
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let mnemonic = Mnemonic::parse_in_normalized(Language::English, &words.join(" "))
            .map_err(seed_error)?;
        let (entropy, len) = mnemonic.to_entropy_array();
        if len != SEED_LEN {
            return Err(SeedError::WrongWordCount(count));
        }
        let mut bytes = [0u8; SEED_LEN];
        bytes.copy_from_slice(&entropy[..SEED_LEN]);
        Ok(Seed(bytes))
    }
}

fn seed_error(error: bip39::Error) -> SeedError {
    match error {
        bip39::Error::UnknownWord(index) => SeedError::UnknownWord(index + 1),
        bip39::Error::InvalidChecksum => SeedError::BadChecksum,
        bip39::Error::BadWordCount(count) => SeedError::WrongWordCount(count),
        _ => SeedError::BadChecksum,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_give_back_the_same_bytes() {
        let bytes: [u8; SEED_LEN] = core::array::from_fn(|i| (i as u8).wrapping_mul(37));
        let words = Seed::from_bytes(bytes).to_words();
        let back = Seed::from_words(&words).unwrap();
        assert_eq!(back.0, bytes);
    }
}
