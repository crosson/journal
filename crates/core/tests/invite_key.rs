// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{from_hex, lookup, named_values, to_hex};
use journal_core::{EntryError, Id, Signature, invite_key};

const VECTORS: &str = include_str!("../../../tests/vectors/invite.txt");

fn journal() -> Id {
    Id::hash_of(b"journal")
}

fn joiner() -> Id {
    Id::hash_of(b"joiner")
}

#[test]
fn invite_signature_checks_out() {
    let key = invite_key(&[1; 32]);
    let sig = key.sign_invite(&journal(), &joiner());
    assert_eq!(
        key.public_key().verify_invite(&journal(), &joiner(), &sig),
        Ok(())
    );
}

#[test]
fn invite_signature_names_one_person_in_one_journal() {
    let key = invite_key(&[1; 32]);
    let sig = key.sign_invite(&journal(), &joiner());
    let public = key.public_key();
    let someone_else = Id::hash_of(b"someone else");
    let other_journal = Id::hash_of(b"other journal");
    assert_eq!(
        public.verify_invite(&journal(), &someone_else, &sig),
        Err(EntryError::BadSignature)
    );
    assert_eq!(
        public.verify_invite(&other_journal, &joiner(), &sig),
        Err(EntryError::BadSignature)
    );
}

#[test]
fn invite_signature_is_not_an_entry_signature() {
    // Labels keep the two kinds of signature apart (SPEC §13.1).
    let key = invite_key(&[1; 32]);
    let entry_sig = key.sign_entry_id(&joiner());
    assert_eq!(
        key.public_key()
            .verify_invite(&journal(), &joiner(), &entry_sig),
        Err(EntryError::BadSignature)
    );
}

#[test]
fn different_secrets_give_different_keys() {
    assert_ne!(
        invite_key(&[1; 32]).public_key(),
        invite_key(&[2; 32]).public_key()
    );
}

/// The bytes must match the file, so the formula never changes by accident.
#[test]
fn invite_vectors_match() {
    let values = named_values(VECTORS);
    let secret: [u8; 32] = from_hex(lookup(&values, "secret")).try_into().unwrap();
    let journal = Id::from_bytes(&from_hex(lookup(&values, "journal"))).unwrap();
    let joiner = Id::from_bytes(&from_hex(lookup(&values, "joiner"))).unwrap();
    let key = invite_key(&secret);
    assert_eq!(
        to_hex(key.public_key().as_bytes()),
        lookup(&values, "invite_pub")
    );
    let sig = key.sign_invite(&journal, &joiner);
    assert_eq!(to_hex(sig.as_bytes()), lookup(&values, "invite_sig"));
    let from_file = Signature::from_bytes(&from_hex(lookup(&values, "invite_sig"))).unwrap();
    assert_eq!(
        key.public_key()
            .verify_invite(&journal, &joiner, &from_file),
        Ok(())
    );
}

/// Prints invite.txt. Only run this on purpose, when the formula changes:
/// cargo test -p journal-core --test invite_key print_invite_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_invite_vectors() {
    let secret = [9u8; 32];
    let key = invite_key(&secret);
    println!("secret = {}", to_hex(&secret));
    println!("journal = {}", to_hex(&journal().to_bytes()));
    println!("joiner = {}", to_hex(&joiner().to_bytes()));
    println!("invite_pub = {}", to_hex(key.public_key().as_bytes()));
    let sig = key.sign_invite(&journal(), &joiner());
    println!("invite_sig = {}", to_hex(sig.as_bytes()));
}
