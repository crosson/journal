// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{data_lines, from_hex};
use journal_core::{Seed, SeedError};

const VECTORS: &str = include_str!("../../../tests/vectors/seed_words.txt");

fn vectors() -> Vec<([u8; 32], String)> {
    data_lines(VECTORS)
        .into_iter()
        .map(|line| {
            let (hex, words) = line.split_once('|').unwrap();
            let bytes: [u8; 32] = from_hex(hex.trim()).try_into().unwrap();
            (bytes, words.trim().to_string())
        })
        .collect()
}

#[test]
fn known_seeds_make_known_words() {
    for (bytes, words) in vectors() {
        assert_eq!(Seed::from_bytes(bytes).to_words(), words);
    }
}

#[test]
fn known_words_make_known_seeds() {
    for (bytes, words) in vectors() {
        let seed = Seed::from_words(&words).unwrap();
        assert_eq!(seed.to_words(), Seed::from_bytes(bytes).to_words());
    }
}

#[test]
fn every_byte_value_round_trips() {
    for n in 0..=255u8 {
        let bytes: [u8; 32] = core::array::from_fn(|i| n.wrapping_mul(31).wrapping_add(i as u8));
        let words = Seed::from_bytes(bytes).to_words();
        assert_eq!(words.split(' ').count(), 24);
        let back = Seed::from_words(&words).unwrap();
        assert_eq!(back.to_words(), words, "seed byte {n}");
    }
}

#[test]
fn case_and_spaces_do_not_matter() {
    let (_, words) = vectors().remove(1);
    let messy = format!("  {}\n", words.to_uppercase().replace(' ', " \t  "));
    let seed = Seed::from_words(&messy).unwrap();
    assert_eq!(seed.to_words(), words);
}

#[test]
fn wrong_word_count_is_refused() {
    let (_, words) = vectors().remove(0);
    let list: Vec<&str> = words.split(' ').collect();
    for count in [0, 1, 12, 23, 25] {
        let text = list
            .iter()
            .cycle()
            .take(count)
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            Seed::from_words(&text).err(),
            Some(SeedError::WrongWordCount(count)),
            "{count}"
        );
    }
}

/// 12-word phrases are valid BIP39, but we only use 24 words.
#[test]
fn valid_twelve_word_phrase_is_refused() {
    let twelve = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    assert_eq!(
        Seed::from_words(twelve).err(),
        Some(SeedError::WrongWordCount(12))
    );
}

#[test]
fn unknown_word_reports_its_position() {
    let (_, words) = vectors().remove(1);
    for position in [1, 7, 24] {
        let mut list: Vec<&str> = words.split(' ').collect();
        list[position - 1] = "notaword";
        assert_eq!(
            Seed::from_words(&list.join(" ")).err(),
            Some(SeedError::UnknownWord(position)),
            "{position}"
        );
    }
}

#[test]
fn typo_or_swap_is_caught_by_checksum() {
    let (_, words) = vectors().remove(2);
    let list: Vec<&str> = words.split(' ').collect();

    let mut changed = list.clone();
    changed[23] = "abandon";
    assert_eq!(
        Seed::from_words(&changed.join(" ")).err(),
        Some(SeedError::BadChecksum)
    );

    let mut swapped = list.clone();
    swapped.swap(0, 1);
    assert_eq!(
        Seed::from_words(&swapped.join(" ")).err(),
        Some(SeedError::BadChecksum)
    );
}
