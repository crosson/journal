// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Sigils, proquint names, and fingerprints (SPEC §4.7).

mod common;

use common::{lookup, named_values};
use journal_core::Id;
use journal_core::display::{
    SIGIL_COLORS, Sigil, full_fingerprint, proquint_name, short_fingerprint, sigil,
};

const VECTORS: &str = include_str!("../../../tests/vectors/display.txt");

/// An ID whose digest we choose, to test exact bit positions.
fn id_with(digest: [u8; 32]) -> Id {
    let mut bytes = vec![1u8];
    bytes.extend_from_slice(&digest);
    Id::from_bytes(&bytes).unwrap()
}

fn with_bytes(at: usize, values: &[u8]) -> Id {
    let mut digest = [0u8; 32];
    digest[at..at + values.len()].copy_from_slice(values);
    id_with(digest)
}

/// Draw a sigil as five lines of `#` and `.`.
fn picture(s: &Sigil) -> String {
    let rows: Vec<String> = s
        .cells
        .iter()
        .map(|row| row.iter().map(|&f| if f { '#' } else { '.' }).collect())
        .collect();
    rows.join("\n")
}

#[test]
fn name_uses_the_first_four_bytes() {
    assert_eq!(
        proquint_name(&with_bytes(0, &[127, 0, 0, 1])),
        "lusab-babad"
    );
    // Bytes after the first four never change the name.
    let mut digest = [0xffu8; 32];
    digest[..4].copy_from_slice(&[127, 0, 0, 1]);
    assert_eq!(proquint_name(&id_with(digest)), "lusab-babad");
}

#[test]
fn all_zero_grid_is_blank() {
    assert_eq!(
        picture(&sigil(&with_bytes(4, &[0, 0]))),
        ".....\n.....\n.....\n.....\n....."
    );
}

/// Bit 14 is row 0 col 0, bit 13 is row 0 col 1, … bit 0 is row 4 col 2.
#[test]
fn each_grid_bit_fills_one_cell_and_its_mirror() {
    for bit in 0..15u16 {
        let g = 1u16 << bit;
        let s = sigil(&with_bytes(4, &g.to_be_bytes()));
        let n = 14 - usize::from(bit);
        let (row, col) = (n / 3, n % 3);
        for (r, cells) in s.cells.iter().enumerate() {
            for (c, &filled) in cells.iter().enumerate() {
                let want = r == row && (c == col || c == 4 - col);
                assert_eq!(filled, want, "bit {bit} cell ({r},{c})");
            }
        }
    }
}

#[test]
fn top_grid_bit_is_unused() {
    let s = sigil(&with_bytes(4, &[0x80, 0x00]));
    assert_eq!(s, sigil(&with_bytes(4, &[0, 0])));
}

#[test]
fn full_grid_and_a_known_pattern() {
    let full = sigil(&with_bytes(4, &[0x7f, 0xff]));
    assert_eq!(picture(&full), "#####\n#####\n#####\n#####\n#####");
    // Rows from bits: 101, 010, 111, 000, 100  →  g = 0b0_101_010_111_000_100
    let s = sigil(&with_bytes(4, &0b0101_0101_1100_0100u16.to_be_bytes()));
    assert_eq!(picture(&s), "#.#.#\n.#.#.\n#####\n.....\n#...#");
}

#[test]
fn every_sigil_is_mirrored() {
    for n in 0..500u32 {
        let s = sigil(&Id::hash_of(&n.to_be_bytes()));
        for row in s.cells {
            assert_eq!(row[0], row[4]);
            assert_eq!(row[1], row[3]);
        }
    }
}

#[test]
fn color_is_the_top_half_of_byte_six() {
    for index in 0..16u8 {
        let s = sigil(&with_bytes(6, &[(index << 4) | 0x0f]));
        assert_eq!(s.color, index);
        assert_eq!(s.color_hex(), SIGIL_COLORS[usize::from(index)].0);
        assert_eq!(s.color_name(), SIGIL_COLORS[usize::from(index)].1);
    }
    assert_eq!(sigil(&with_bytes(6, &[0x00])).color_name(), "red");
    assert_eq!(sigil(&with_bytes(6, &[0xff])).color_name(), "gold");
}

#[test]
fn colors_are_sixteen_distinct_hex_values() {
    for (i, (hex, name)) in SIGIL_COLORS.iter().enumerate() {
        assert_eq!(hex.len(), 7, "{name}");
        assert!(hex.starts_with('#') && hex[1..].chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!SIGIL_COLORS[..i].iter().any(|(h, n)| h == hex || n == name));
    }
}

#[test]
fn fingerprint_formats() {
    let mut digest = [0u8; 32];
    for (i, b) in digest.iter_mut().enumerate() {
        *b = i as u8 * 8 + 1;
    }
    let id = id_with(digest);
    assert_eq!(short_fingerprint(&id), "0109-1119-2129-3139");
    let full = full_fingerprint(&id);
    assert_eq!(full.len(), 64 + 15);
    assert!(full.starts_with("0109-1119-2129-3139-4149"));
    assert!(full.ends_with("f1f9"));
    assert_eq!(full.split('-').count(), 16);
}

/// Real IDs, locked to the vector file so the rules never change by accident.
#[test]
fn display_vectors_match() {
    let values = named_values(VECTORS);
    for name in ["a", "b", "rc forum"] {
        let id = Id::hash_of(name.as_bytes());
        let s = sigil(&id);
        let key = |field: &str| format!("{name}.{field}");
        assert_eq!(proquint_name(&id), lookup(&values, &key("name")));
        assert_eq!(s.color_name(), lookup(&values, &key("color")));
        assert_eq!(
            picture(&s).replace('\n', "/").replace('#', "X"),
            lookup(&values, &key("grid"))
        );
        assert_eq!(short_fingerprint(&id), lookup(&values, &key("short")));
        assert_eq!(full_fingerprint(&id), lookup(&values, &key("full")));
    }
}

/// Prints display.txt. Only run this on purpose, when the rules change:
/// cargo test -p journal-core --test display print_display_vectors -- --ignored --nocapture
#[test]
#[ignore]
fn print_display_vectors() {
    for name in ["a", "b", "rc forum"] {
        let id = Id::hash_of(name.as_bytes());
        let s = sigil(&id);
        println!("{name}.name = {}", proquint_name(&id));
        println!("{name}.color = {}", s.color_name());
        println!(
            "{name}.grid = {}",
            picture(&s).replace('\n', "/").replace('#', "X")
        );
        println!("{name}.short = {}", short_fingerprint(&id));
        println!("{name}.full = {}", full_fingerprint(&id));
    }
}
