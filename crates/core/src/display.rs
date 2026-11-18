//! Names and pictures for IDs, for recognition only (SPEC §4.7).

use crate::id::Id;

const CONSONANTS: &[u8; 16] = b"bdfghjklmnprstvz";
const VOWELS: &[u8; 4] = b"aiou";

/// Empty cells use this fixed light tile, in every theme.
pub const SIGIL_TILE: &str = "#f5f5f5";

/// The 16 fill colors, in order (SPEC §4.7).
pub const SIGIL_COLORS: [(&str, &str); 16] = [
    ("#e6194b", "red"),
    ("#3cb44b", "green"),
    ("#4363d8", "blue"),
    ("#f58231", "orange"),
    ("#911eb4", "purple"),
    ("#42d4f4", "cyan"),
    ("#f032e6", "magenta"),
    ("#469990", "teal"),
    ("#9a6324", "brown"),
    ("#800000", "maroon"),
    ("#808000", "olive"),
    ("#000075", "navy"),
    ("#000000", "black"),
    ("#a9a9a9", "grey"),
    ("#bfef45", "lime"),
    ("#b8860b", "gold"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sigil {
    /// `cells[row][column]`, true = filled. Columns 3 and 4 mirror 1 and 0.
    pub cells: [[bool; 5]; 5],
    /// Index into `SIGIL_COLORS`.
    pub color: u8,
}

impl Sigil {
    pub fn color_hex(&self) -> &'static str {
        SIGIL_COLORS[usize::from(self.color & 15)].0
    }

    pub fn color_name(&self) -> &'static str {
        SIGIL_COLORS[usize::from(self.color & 15)].1
    }
}

/// The pronounceable name, like "lusab-dorif". Clients add "~" for identities.
pub fn proquint_name(id: &Id) -> String {
    let d = id.digest();
    proquint(&[d[0], d[1], d[2], d[3]])
}

pub fn sigil(id: &Id) -> Sigil {
    let d = id.digest();
    let grid = u16::from_be_bytes([d[4], d[5]]);
    let mut cells = [[false; 5]; 5];
    for (r, row) in cells.iter_mut().enumerate() {
        for c in 0..3 {
            let filled = (grid >> (14 - (3 * r + c))) & 1 == 1;
            row[c] = filled;
            row[4 - c] = filled;
        }
    }
    Sigil {
        cells,
        color: d[6] >> 4,
    }
}

/// The first 8 bytes in hex, like "1ba9-c263-09fd-6586".
pub fn short_fingerprint(id: &Id) -> String {
    grouped_hex(&id.digest()[..8])
}

/// All 32 bytes in hex, in groups of 4 digits.
pub fn full_fingerprint(id: &Id) -> String {
    grouped_hex(id.digest())
}

/// Each pair of bytes is one five-letter word.
fn proquint(bytes: &[u8; 4]) -> String {
    let first = proquint_word(u16::from_be_bytes([bytes[0], bytes[1]]));
    let second = proquint_word(u16::from_be_bytes([bytes[2], bytes[3]]));
    format!("{first}-{second}")
}

fn proquint_word(w: u16) -> String {
    let consonant = |shift: u16| char::from(CONSONANTS[usize::from((w >> shift) & 15)]);
    let vowel = |shift: u16| char::from(VOWELS[usize::from((w >> shift) & 3)]);
    [
        consonant(12),
        vowel(10),
        consonant(6),
        vowel(4),
        consonant(0),
    ]
    .iter()
    .collect()
}

fn grouped_hex(bytes: &[u8]) -> String {
    let groups: Vec<String> = bytes
        .chunks(2)
        .map(|pair| pair.iter().map(|b| format!("{b:02x}")).collect())
        .collect();
    groups.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known answers from the proquint paper (IPv4 addresses).
    #[test]
    fn proquint_paper_examples() {
        assert_eq!(proquint(&[127, 0, 0, 1]), "lusab-babad");
        assert_eq!(proquint(&[63, 84, 220, 193]), "gutih-tugad");
        assert_eq!(proquint(&[63, 118, 7, 35]), "gutuk-bisog");
        assert_eq!(proquint(&[140, 98, 193, 141]), "mudof-sakat");
        assert_eq!(proquint(&[64, 255, 6, 200]), "haguz-biram");
        assert_eq!(proquint(&[128, 30, 52, 45]), "mabiv-gibot");
        assert_eq!(proquint(&[147, 67, 119, 2]), "natag-lisaf");
        assert_eq!(proquint(&[212, 58, 253, 68]), "tibup-zujah");
        assert_eq!(proquint(&[216, 35, 68, 215]), "tobog-higil");
        assert_eq!(proquint(&[216, 68, 232, 21]), "todah-vobij");
        assert_eq!(proquint(&[198, 81, 129, 136]), "sinid-makam");
        assert_eq!(proquint(&[12, 110, 110, 204]), "budov-kuras");
    }

    #[test]
    fn proquint_edges() {
        assert_eq!(proquint(&[0, 0, 0, 0]), "babab-babab");
        assert_eq!(proquint(&[255, 255, 255, 255]), "zuzuz-zuzuz");
    }
}
