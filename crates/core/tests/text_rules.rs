// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_core::TextError;
use journal_core::text::{check_line, check_multiline};

/// Every banned character, with both ends of each range (SPEC §8).
const BANNED: [char; 27] = [
    '\u{061C}',
    '\u{200E}',
    '\u{200F}',
    '\u{202A}',
    '\u{202E}',
    '\u{2066}',
    '\u{2069}',
    '\u{00AD}',
    '\u{034F}',
    '\u{180E}',
    '\u{200B}',
    '\u{2060}',
    '\u{2064}',
    '\u{FEFF}',
    '\u{115F}',
    '\u{1160}',
    '\u{3164}',
    '\u{FFA0}',
    '\u{E0000}',
    '\u{E007F}',
    '\u{E0041}',
    '\u{202B}',
    '\u{202C}',
    '\u{202D}',
    '\u{2067}',
    '\u{2068}',
    '\u{2061}',
];

#[test]
fn real_names_pass() {
    let names = [
        "RC Hobbyist Forum",
        "围棋",                          // Two characters is a full name in Chinese.
        "a",                             // No minimum length.
        "می\u{200C}خواهم",               // Persian needs the zero-width non-joiner.
        "👨\u{200D}👩\u{200D}👧 Family", // Emoji need the zero-width joiner.
        "I \u{2764}\u{FE0F} skiing",     // Variation selector for color emoji.
        "Ünïcödé façade",
    ];
    for name in names {
        assert_eq!(check_line(name, 64), Ok(()), "{name:?}");
    }
}

#[test]
fn banned_characters_fail_in_one_line_text() {
    for c in BANNED {
        let name = format!("ab{c}cd");
        assert_eq!(
            check_line(&name, 64),
            Err(TextError::InvisibleCharacter),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn neighbors_of_banned_ranges_pass() {
    // Just outside each range, so the ranges aren't too wide.
    let neighbors = [
        '\u{200D}',
        '\u{2029}',
        '\u{202F}',
        '\u{2065}',
        '\u{206A}',
        '\u{E0080}',
    ];
    for c in neighbors {
        let name = format!("ab{c}cd");
        assert_ne!(
            check_line(&name, 64),
            Err(TextError::InvisibleCharacter),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn control_characters_fail_in_one_line_text() {
    for c in [
        '\u{0}', '\n', '\t', '\r', '\u{1F}', '\u{7F}', '\u{85}', '\u{9F}',
    ] {
        let name = format!("ab{c}cd");
        assert_eq!(
            check_line(&name, 64),
            Err(TextError::ControlCharacter),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn blank_names_fail() {
    for name in ["", " ", "   ", "\u{A0}", "\u{3000}", "\u{2003} \u{202F}"] {
        assert_eq!(check_line(name, 64), Err(TextError::Blank), "{name:?}");
    }
}

#[test]
fn invisible_only_names_fail() {
    for name in ["\u{3164}", "\u{115F}\u{1160}", "\u{200B}"] {
        assert_eq!(
            check_line(name, 64),
            Err(TextError::InvisibleCharacter),
            "{name:?}"
        );
    }
}

#[test]
fn length_counts_code_points() {
    assert_eq!(check_line(&"a".repeat(64), 64), Ok(()));
    assert_eq!(check_line(&"a".repeat(65), 64), Err(TextError::TooLong));

    // A family emoji is 5 code points: 3 people and 2 joiners.
    let family = "👨\u{200D}👩\u{200D}👧";
    assert_eq!(family.chars().count(), 5);
    assert_eq!(check_line(&family.repeat(12), 64), Ok(()));
    assert_eq!(check_line(&family.repeat(13), 64), Err(TextError::TooLong));

    // "é" written as e plus an accent mark is 2 code points.
    assert_eq!(check_line(&"e\u{301}".repeat(32), 64), Ok(()));
    assert_eq!(
        check_line(&"e\u{301}".repeat(33), 64),
        Err(TextError::TooLong)
    );
}

#[test]
fn multiline_allows_line_feed_and_tab() {
    assert_eq!(
        check_multiline("line one\nline two\n\tindented", 500),
        Ok(())
    );
    assert_eq!(
        check_multiline("", 500),
        Ok(()),
        "descriptions may be empty"
    );
}

#[test]
fn multiline_refuses_other_control_characters() {
    for c in ['\r', '\u{0}', '\u{1B}', '\u{7F}', '\u{85}'] {
        let text = format!("one{c}two");
        assert_eq!(
            check_multiline(&text, 500),
            Err(TextError::ControlCharacter),
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn multiline_does_not_ban_invisible_characters() {
    // The invisible-character ban is for names and titles only (SPEC §8).
    assert_eq!(check_multiline("zero\u{200B}width", 500), Ok(()));
}

#[test]
fn multiline_length() {
    assert_eq!(check_multiline(&"a".repeat(500), 500), Ok(()));
    assert_eq!(
        check_multiline(&"a".repeat(501), 500),
        Err(TextError::TooLong)
    );
}
