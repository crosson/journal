// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Private journal login signatures (SPEC §13.1, §14.7).

mod common;

use common::{from_hex, lookup, named_values, to_hex};
use journal_core::{Challenge, Id, SecretKey, Signature};

const VECTORS: &str = include_str!("../../../tests/vectors/challenge.txt");

fn journal() -> Id {
    Id::hash_of(b"a private journal")
}

const THEIR_NONCE: [u8; 32] = [1; 32];
const OWN_NONCE: [u8; 32] = [2; 32];
const THEIR_NODE: [u8; 32] = [3; 32];
const OWN_NODE: [u8; 32] = [4; 32];

fn challenge(journal: &Id) -> Challenge<'_> {
    Challenge {
        journal,
        their_nonce: &THEIR_NONCE,
        own_nonce: &OWN_NONCE,
        their_node: &THEIR_NODE,
        own_node: &OWN_NODE,
    }
}

#[test]
fn a_login_signature_checks_out() {
    let key = SecretKey::from_bytes(&[7; 32]);
    let id = journal();
    let sig = key.sign_challenge(&challenge(&id));
    assert_eq!(
        key.public_key().verify_challenge(&challenge(&id), &sig),
        Ok(())
    );
}

#[test]
fn changing_any_part_breaks_it() {
    let key = SecretKey::from_bytes(&[7; 32]);
    let id = journal();
    let sig = key.sign_challenge(&challenge(&id));
    let other_journal = Id::hash_of(b"another journal");
    let other = [9u8; 32];
    let changed = [
        Challenge {
            journal: &other_journal,
            ..challenge(&id)
        },
        Challenge {
            their_nonce: &other,
            ..challenge(&id)
        },
        Challenge {
            own_nonce: &other,
            ..challenge(&id)
        },
        Challenge {
            their_node: &other,
            ..challenge(&id)
        },
        Challenge {
            own_node: &other,
            ..challenge(&id)
        },
    ];
    for (n, wrong) in changed.iter().enumerate() {
        assert!(
            key.public_key().verify_challenge(wrong, &sig).is_err(),
            "part {n}"
        );
    }
}

#[test]
fn the_two_sides_cannot_be_swapped() {
    let key = SecretKey::from_bytes(&[7; 32]);
    let id = journal();
    let sig = key.sign_challenge(&challenge(&id));
    let swapped = Challenge {
        journal: &id,
        their_nonce: &OWN_NONCE,
        own_nonce: &THEIR_NONCE,
        their_node: &OWN_NODE,
        own_node: &THEIR_NODE,
    };
    assert!(key.public_key().verify_challenge(&swapped, &sig).is_err());
}

#[test]
fn login_and_entry_signatures_never_mix() {
    let key = SecretKey::from_bytes(&[7; 32]);
    let id = journal();
    let login = key.sign_challenge(&challenge(&id));
    let entry = Id::hash_of(b"an entry");
    assert!(key.public_key().verify_entry_id(&entry, &login).is_err());
    let entry_sig = key.sign_entry_id(&entry);
    assert!(
        key.public_key()
            .verify_challenge(&challenge(&id), &entry_sig)
            .is_err()
    );
}

/// Mallory sits between Alice and Bob and passes Alice's nonce to Bob.
/// Bob's answer names his link with Mallory, so Alice refuses it.
#[test]
fn a_relayed_answer_fails() {
    let bob = SecretKey::from_bytes(&[2; 32]);
    let id = journal();
    let (alice_node, bob_node, mallory_node) = ([10u8; 32], [20u8; 32], [30u8; 32]);
    let alice_nonce = [5u8; 32];
    let mallory_nonce = [6u8; 32];
    // Bob thinks he is talking to Mallory.
    let bob_signed = bob.sign_challenge(&Challenge {
        journal: &id,
        their_nonce: &alice_nonce,
        own_nonce: &mallory_nonce,
        their_node: &mallory_node,
        own_node: &bob_node,
    });
    // Alice checks it as Mallory's answer on her link with Mallory.
    let on_alices_link = Challenge {
        journal: &id,
        their_nonce: &alice_nonce,
        own_nonce: &mallory_nonce,
        their_node: &alice_node,
        own_node: &mallory_node,
    };
    assert!(
        bob.public_key()
            .verify_challenge(&on_alices_link, &bob_signed)
            .is_err()
    );
}

#[test]
fn challenge_vectors_match() {
    let values = named_values(VECTORS);
    let key = SecretKey::from_bytes(&from_hex(lookup(&values, "secret")).try_into().unwrap());
    let id = Id::from_bytes(&from_hex(lookup(&values, "journal"))).unwrap();
    let sig = key.sign_challenge(&challenge(&id));
    assert_eq!(to_hex(sig.as_bytes()), lookup(&values, "sig"));
    let from_file = Signature::from_bytes(&from_hex(lookup(&values, "sig"))).unwrap();
    assert_eq!(
        key.public_key()
            .verify_challenge(&challenge(&id), &from_file),
        Ok(())
    );
}

/// Prints challenge.txt. Only run this on purpose, when the formula changes:
/// cargo test -p journal-core --test challenge print_challenge_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_challenge_vectors() {
    let secret = [7u8; 32];
    let id = journal();
    println!("secret = {}", to_hex(&secret));
    println!("journal = {}", to_hex(&id.to_bytes()));
    let sig = SecretKey::from_bytes(&secret).sign_challenge(&challenge(&id));
    println!("sig = {}", to_hex(sig.as_bytes()));
}
