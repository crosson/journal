// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{from_hex, lookup, named_values, to_hex};
use journal_core::{Id, PublicKey, Seed, next_root_hash, root_key};

const VECTORS: &str = include_str!("../../../tests/vectors/derive.txt");

fn test_seed() -> Seed {
    Seed::from_bytes([7u8; 32])
}

fn root_pub(seed: &Seed, identity: u32, root: u32) -> PublicKey {
    root_key(seed, identity, root).public_key()
}

#[test]
fn same_seed_same_keys_every_time() {
    let a = Seed::from_bytes([7u8; 32]);
    let b = Seed::from_words(&a.to_words()).unwrap();
    for identity in [0, 1, 500, u32::MAX] {
        for root in [0, 1, 2, u32::MAX] {
            assert_eq!(root_pub(&a, identity, root), root_pub(&b, identity, root));
        }
    }
}

#[test]
fn every_identity_and_root_gets_its_own_key() {
    let seed = test_seed();
    let mut seen = Vec::new();
    for identity in 0..8 {
        for root in 0..8 {
            let key = root_pub(&seed, identity, root);
            assert!(
                !seen.contains(&key),
                "identity {identity} root {root} repeated"
            );
            seen.push(key);
        }
    }
}

/// Identity 1 root 0 must not be the same as identity 0 root 1, and so on.
#[test]
fn identity_and_root_numbers_are_not_mixed_up() {
    let seed = test_seed();
    assert_ne!(root_pub(&seed, 1, 0), root_pub(&seed, 0, 1));
    assert_ne!(root_pub(&seed, 0, 256), root_pub(&seed, 1, 0));
    assert_ne!(root_pub(&seed, 256, 0), root_pub(&seed, 0, 1));
}

#[test]
fn different_seeds_give_different_keys() {
    let a = Seed::from_bytes([7u8; 32]);
    let mut other = [7u8; 32];
    other[31] = 8;
    let b = Seed::from_bytes(other);
    assert_ne!(root_pub(&a, 0, 0), root_pub(&b, 0, 0));
}

#[test]
fn derived_key_signs_and_verifies() {
    let key = root_key(&test_seed(), 0, 0);
    let id = Id::hash_of(b"inception");
    let sig = key.sign_entry_id(&id);
    assert_eq!(key.public_key().verify_entry_id(&id, &sig), Ok(()));
}

/// The commitment in root r is the hash of root r+1, and only that key matches it.
#[test]
fn chain_commitments_link_each_root_to_the_next() {
    let seed = test_seed();
    for root in 0..4 {
        let commitment = next_root_hash(&root_pub(&seed, 0, root + 1));
        assert_eq!(commitment, next_root_hash(&root_pub(&seed, 0, root + 1)));
        assert_ne!(commitment, next_root_hash(&root_pub(&seed, 0, root)));
        assert_ne!(commitment, next_root_hash(&root_pub(&seed, 0, root + 2)));
        assert_ne!(commitment, next_root_hash(&root_pub(&seed, 1, root + 1)));
    }
}

/// The label means the commitment is not just a plain hash of the key.
#[test]
fn commitment_uses_its_label() {
    let key = root_pub(&test_seed(), 0, 1);
    assert_ne!(next_root_hash(&key), Id::hash_of(key.as_bytes()));
}

/// The bytes must match the file, so the formula never changes by accident.
#[test]
fn derive_vectors_match() {
    let values = named_values(VECTORS);
    let seed_bytes: [u8; 32] = from_hex(lookup(&values, "seed")).try_into().unwrap();
    let seed = Seed::from_bytes(seed_bytes);
    for (identity, root) in [(0, 0), (0, 1), (1, 0), (u32::MAX, u32::MAX)] {
        let name = format!("i{identity}.r{root}");
        let public = root_pub(&seed, identity, root);
        assert_eq!(
            to_hex(public.as_bytes()),
            lookup(&values, &format!("{name}.pub"))
        );
        assert_eq!(
            to_hex(&next_root_hash(&public).to_bytes()),
            lookup(&values, &format!("{name}.next_root_hash"))
        );
    }
}

/// Prints derive.txt. Only run this on purpose, when the formula changes:
/// cargo test -p journal-core --test derive print_derive_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_derive_vectors() {
    let seed_bytes = [7u8; 32];
    let seed = Seed::from_bytes(seed_bytes);
    println!("seed = {}", to_hex(&seed_bytes));
    for (identity, root) in [(0, 0), (0, 1), (1, 0), (u32::MAX, u32::MAX)] {
        let name = format!("i{identity}.r{root}");
        let public = root_pub(&seed, identity, root);
        println!("{name}.pub = {}", to_hex(public.as_bytes()));
        println!(
            "{name}.next_root_hash = {}",
            to_hex(&next_root_hash(&public).to_bytes())
        );
    }
}
