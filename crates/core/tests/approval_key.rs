// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{from_hex, lookup, named_values, to_hex};
use journal_core::{EntryError, Id, SecretKey, Signature};

const VECTORS: &str = include_str!("../../../tests/vectors/approval.txt");

fn key() -> SecretKey {
    SecretKey::from_bytes(&[11; 32])
}

#[test]
fn approval_names_one_action_in_one_journal() {
    let journal = Id::hash_of(b"journal");
    let digest = Id::hash_of(b"facts");
    let sig = key().sign_approval(&journal, "role.grant", &digest);
    let public = key().public_key();
    assert_eq!(
        public.verify_approval(&journal, "role.grant", &digest, &sig),
        Ok(())
    );
    let bad = Err(EntryError::BadSignature);
    let other = Id::hash_of(b"other");
    assert_eq!(
        public.verify_approval(&other, "role.grant", &digest, &sig),
        bad
    );
    assert_eq!(
        public.verify_approval(&journal, "role.revoke", &digest, &sig),
        bad
    );
    assert_eq!(
        public.verify_approval(&journal, "role.grant", &other, &sig),
        bad
    );
}

#[test]
fn approval_is_not_an_invite_or_entry_signature() {
    let journal = Id::hash_of(b"journal");
    let digest = Id::hash_of(b"facts");
    let public = key().public_key();
    let entry_sig = key().sign_entry_id(&digest);
    let invite_sig = key().sign_invite(&journal, &digest);
    let bad = Err(EntryError::BadSignature);
    assert_eq!(
        public.verify_approval(&journal, "", &digest, &entry_sig),
        bad
    );
    assert_eq!(
        public.verify_approval(&journal, "", &digest, &invite_sig),
        bad
    );
}

/// The bytes must match the file, so the formula never changes by accident.
#[test]
fn approval_vectors_match() {
    let values = named_values(VECTORS);
    let secret: [u8; 32] = from_hex(lookup(&values, "secret")).try_into().unwrap();
    let journal = Id::from_bytes(&from_hex(lookup(&values, "journal"))).unwrap();
    let digest = Id::from_bytes(&from_hex(lookup(&values, "digest"))).unwrap();
    let entry_type = lookup(&values, "entry_type");
    let key = SecretKey::from_bytes(&secret);
    let sig = key.sign_approval(&journal, entry_type, &digest);
    assert_eq!(to_hex(sig.as_bytes()), lookup(&values, "sig"));
    let from_file = Signature::from_bytes(&from_hex(lookup(&values, "sig"))).unwrap();
    assert_eq!(
        key.public_key()
            .verify_approval(&journal, entry_type, &digest, &from_file),
        Ok(())
    );
}

/// Prints approval.txt. Only run this on purpose, when the formula changes:
/// cargo test -p journal-core --test approval_key print_approval_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_approval_vectors() {
    let journal = Id::hash_of(b"journal");
    let digest = Id::hash_of(b"facts");
    println!("secret = {}", to_hex(&[11; 32]));
    println!("journal = {}", to_hex(&journal.to_bytes()));
    println!("entry_type = role.grant");
    println!("digest = {}", to_hex(&digest.to_bytes()));
    let sig = key().sign_approval(&journal, "role.grant", &digest);
    println!("sig = {}", to_hex(sig.as_bytes()));
}
