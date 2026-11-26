//! Your seed, sealed with a passphrase (SPEC §4.1: stored encrypted at
//! rest). Argon2id makes guessing the passphrase slow; ChaCha20-Poly1305
//! seals the seed and notices any change to the file.
//!
//! ```text
//! seed.sealed:
//!   jrnl sealed seed v1
//!   argon2id m=65536 t=3 p=1
//!   salt <16 bytes hex>
//!   nonce <12 bytes hex>
//!   sealed <hex: the seed's 24 words, and the 16-byte tag>
//! ```
//!
//! The first two lines are bound into the seal, so the cost can't be
//! lowered without the file failing to open. The CLI's testing seed is the
//! plain `seed` file next to it (SPEC §3).

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use journal_core::identity::{IdentityFacts, read_identity_facts};
use journal_core::seed::SEED_LEN;
use journal_core::{Seed, Zeroize, Zeroizing, root_key};
use journal_store::IdentityStore;

use crate::error::DaemonError;
use crate::hex::{from_hex, to_hex};
use crate::home::{Home, create_private_file};
use crate::me;
use crate::sign::random_32;

const FILE: &str = "seed.sealed";
const TEMP_FILE: &str = "seed.sealed.new";
const PLAIN_FILE: &str = "seed";
const HEADER: &str = "jrnl sealed seed v1";
const MAX_FILE_BYTES: u64 = 4096;
/// 24 words of up to 8 letters, spaces, and the tag, with room to spare.
const MAX_SEALED_BYTES: usize = 512;

/// Shorter passphrases are refused.
pub const MIN_PASSPHRASE_CHARS: usize = 8;

/// How hard Argon2id works: memory in KiB, passes, and lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

impl Cost {
    /// 64 MiB and 3 passes: about a second on a laptop.
    pub const NORMAL: Cost = Cost {
        memory_kib: 64 * 1024,
        passes: 3,
        lanes: 1,
    };

    /// Costs a file may ask for. Anything else is refused, so a damaged
    /// file can't make us use a huge amount of memory or time.
    fn is_sane(&self) -> bool {
        (8..=1024 * 1024).contains(&self.memory_kib)
            && (1..=10).contains(&self.passes)
            && (1..=4).contains(&self.lanes)
    }

    fn line(&self) -> String {
        format!(
            "argon2id m={} t={} p={}",
            self.memory_kib, self.passes, self.lanes
        )
    }
}

/// Where this home's seed is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedState {
    /// No seed yet: the app's first run.
    None,
    /// Only the CLI's plain testing seed.
    Plain,
    /// Sealed with a passphrase.
    Sealed,
}

pub fn seed_state(home: &Home) -> SeedState {
    if sealed_path(home).exists() {
        SeedState::Sealed
    } else if plain_path(home).exists() {
        SeedState::Plain
    } else {
        SeedState::None
    }
}

/// A fresh seed from the system's randomness.
pub fn new_seed() -> Result<Seed, DaemonError> {
    let mut bytes: [u8; SEED_LEN] = random_32()?;
    let seed = Seed::from_bytes(bytes);
    bytes.zeroize();
    Ok(seed)
}

/// Seal the seed with this passphrase, replacing any sealed seed.
pub fn seal(home: &Home, seed: &Seed, passphrase: &str) -> Result<(), DaemonError> {
    seal_with(home, seed, passphrase, Cost::NORMAL)
}

/// Like `seal`, at this cost. Tests use a low one to stay fast.
pub fn seal_with(
    home: &Home,
    seed: &Seed,
    passphrase: &str,
    cost: Cost,
) -> Result<(), DaemonError> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(DaemonError::ShortPassphrase);
    }
    let salt = random_32()?;
    let salt = &salt[..16];
    let nonce_bytes = random_32()?;
    let nonce: [u8; 12] = nonce_bytes[..12]
        .try_into()
        .map_err(|_| DaemonError::NoRandomness)?;
    let cost_line = cost.line();
    let cipher = cipher_for(passphrase, salt, cost)?;
    let aad = format!("{HEADER}\n{cost_line}");
    let words = Zeroizing::new(seed.to_words());
    let payload = Payload {
        msg: words.as_bytes(),
        aad: aad.as_bytes(),
    };
    let sealed = cipher
        .encrypt(&Nonce::from(nonce), payload)
        .map_err(|_| DaemonError::BadSeedFile)?;
    let text = format!(
        "{HEADER}\n{cost_line}\nsalt {}\nnonce {}\nsealed {}\n",
        to_hex(salt),
        to_hex(&nonce),
        to_hex(&sealed)
    );
    let temp = home.dir().join(TEMP_FILE);
    let mut file = create_private_file(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&temp, sealed_path(home))?;
    Ok(())
}

/// Open the sealed seed. A wrong passphrase and a changed file look the
/// same: the seal won't open.
pub fn unseal(home: &Home, passphrase: &str) -> Result<Seed, DaemonError> {
    let text = read_capped(sealed_path(home))?.ok_or(DaemonError::NoSeed)?;
    let file = parse(&text).ok_or(DaemonError::BadSeedFile)?;
    let cipher = cipher_for(passphrase, &file.salt, file.cost)?;
    let aad = format!("{HEADER}\n{}", file.cost.line());
    let payload = Payload {
        msg: &file.sealed,
        aad: aad.as_bytes(),
    };
    let opened = Zeroizing::new(
        cipher
            .decrypt(&Nonce::from(file.nonce), payload)
            .map_err(|_| DaemonError::WrongPassphrase)?,
    );
    let words = std::str::from_utf8(&opened).map_err(|_| DaemonError::BadSeedFile)?;
    Seed::from_words(words).map_err(|_| DaemonError::BadSeedFile)
}

/// Change your passphrase: the old one opens the seed, the new one seals
/// it again. A wrong old one changes nothing.
pub fn change_passphrase(home: &Home, old: &str, new: &str) -> Result<Seed, DaemonError> {
    change_passphrase_with(home, old, new, Cost::NORMAL)
}

/// Returns the seed, so the caller can renew certs while it is open.
pub fn change_passphrase_with(
    home: &Home,
    old: &str,
    new: &str,
    cost: Cost,
) -> Result<Seed, DaemonError> {
    let seed = unseal(home, old)?;
    seal_with(home, &seed, new, cost)?;
    Ok(seed)
}

/// Forgot your passphrase: seal your seed again from your 24 words, with a
/// new passphrase. The words must be the seed your identities came from.
pub fn reset_passphrase(home: &Home, words: &str, passphrase: &str) -> Result<(), DaemonError> {
    reset_passphrase_with(home, words, passphrase, Cost::NORMAL)
}

pub fn reset_passphrase_with(
    home: &Home,
    words: &str,
    passphrase: &str,
    cost: Cost,
) -> Result<(), DaemonError> {
    let seed = Seed::from_words(words).map_err(|_| DaemonError::WrongWords)?;
    if !made_my_identities(home, &seed)? {
        return Err(DaemonError::WrongWords);
    }
    seal_with(home, &seed, passphrase, cost)
}

/// Did this seed make every identity of yours? Each identity's first entry
/// names its first root key, which the seed must make (SPEC §4.1). With
/// no identities yet, any seed will do: there is nothing to protect.
fn made_my_identities(home: &Home, seed: &Seed) -> Result<bool, DaemonError> {
    let store = IdentityStore::open(&home.identities_dir())?;
    for mine in me::list(home)? {
        let first = store
            .entries(&mine.id)?
            .into_iter()
            .find(|e| e.id == mine.id);
        let Some(first) = first else {
            return Ok(false);
        };
        let made = root_key(seed, mine.branch, 0).public_key();
        match read_identity_facts(&first.envelope) {
            Ok(IdentityFacts::Inception { root_pub, .. }) if root_pub == made => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Seal the CLI's plain seed, check it opens, then remove the plain file.
pub fn protect_plain(home: &Home, passphrase: &str) -> Result<(), DaemonError> {
    protect_plain_with(home, passphrase, Cost::NORMAL)
}

pub fn protect_plain_with(home: &Home, passphrase: &str, cost: Cost) -> Result<(), DaemonError> {
    let words = Zeroizing::new(read_capped(plain_path(home))?.ok_or(DaemonError::NoSeed)?);
    let seed = Seed::from_words(words.trim()).map_err(|_| DaemonError::BadSeedFile)?;
    seal_with(home, &seed, passphrase, cost)?;
    let opened = Zeroizing::new(unseal(home, passphrase)?.to_words());
    if *opened != *Zeroizing::new(seed.to_words()) {
        return Err(DaemonError::BadSeedFile);
    }
    fs::remove_file(plain_path(home))?;
    Ok(())
}

fn sealed_path(home: &Home) -> PathBuf {
    home.dir().join(FILE)
}

fn plain_path(home: &Home) -> PathBuf {
    home.dir().join(PLAIN_FILE)
}

fn cipher_for(passphrase: &str, salt: &[u8], cost: Cost) -> Result<ChaCha20Poly1305, DaemonError> {
    if !cost.is_sane() {
        return Err(DaemonError::BadSeedFile);
    }
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32))
        .map_err(|_| DaemonError::BadSeedFile)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut *key)
        .map_err(|_| DaemonError::BadSeedFile)?;
    let mut cipher_key = Key::from(*key);
    let cipher = ChaCha20Poly1305::new(&cipher_key);
    cipher_key.zeroize();
    Ok(cipher)
}

struct SealedFile {
    cost: Cost,
    salt: Vec<u8>,
    nonce: [u8; 12],
    sealed: Vec<u8>,
}

/// The file's five lines, or None if any is not exactly as written.
fn parse(text: &str) -> Option<SealedFile> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let cost = parse_cost(lines.next()?)?;
    let salt = from_hex(lines.next()?.strip_prefix("salt ")?)?;
    let nonce = from_hex(lines.next()?.strip_prefix("nonce ")?)?
        .try_into()
        .ok()?;
    let sealed = from_hex(lines.next()?.strip_prefix("sealed ")?)?;
    let sizes_ok = salt.len() == 16 && (17..=MAX_SEALED_BYTES).contains(&sealed.len());
    (sizes_ok && lines.next().is_none() && cost.line().len() < 64).then_some(SealedFile {
        cost,
        salt,
        nonce,
        sealed,
    })
}

fn parse_cost(line: &str) -> Option<Cost> {
    let rest = line.strip_prefix("argon2id ")?;
    let mut parts = rest.split(' ');
    let number =
        |part: Option<&str>, key: &str| -> Option<u32> { part?.strip_prefix(key)?.parse().ok() };
    let cost = Cost {
        memory_kib: number(parts.next(), "m=")?,
        passes: number(parts.next(), "t=")?,
        lanes: number(parts.next(), "p=")?,
    };
    (parts.next().is_none() && cost.is_sane() && cost.line() == line).then_some(cost)
}

/// A small file's text, or None if there is none. Too big is damaged.
fn read_capped(path: PathBuf) -> Result<Option<String>, DaemonError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|_| DaemonError::BadSeedFile)?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(DaemonError::BadSeedFile);
    }
    Ok(Some(text))
}
