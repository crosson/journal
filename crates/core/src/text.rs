//! Text rules for words people write (SPEC §8, protocol level 1).
//! Every list here is fixed. Never swap in a Unicode library: its lists change
//! between versions, and peers must always agree.

use crate::error::TextError;

/// Check one-line text like a name or title. `max` counts code points.
pub fn check_line(text: &str, max: usize) -> Result<(), TextError> {
    check_length(text, max)?;
    if text.chars().any(is_control) {
        return Err(TextError::ControlCharacter);
    }
    if text.chars().any(is_banned_in_line) {
        return Err(TextError::InvisibleCharacter);
    }
    if text.chars().all(is_space) {
        return Err(TextError::Blank);
    }
    Ok(())
}

/// Check multi-line text like a description or post body. `max` counts code points.
pub fn check_multiline(text: &str, max: usize) -> Result<(), TextError> {
    check_length(text, max)?;
    let allowed = |c: char| c == '\n' || c == '\t';
    if text.chars().any(|c| is_control(c) && !allowed(c)) {
        return Err(TextError::ControlCharacter);
    }
    Ok(())
}

fn check_length(text: &str, max: usize) -> Result<(), TextError> {
    if text.chars().count() > max {
        return Err(TextError::TooLong);
    }
    Ok(())
}

fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1F}' | '\u{7F}'..='\u{9F}')
}

/// Direction controls, invisible characters, Hangul fillers, and tag characters.
fn is_banned_in_line(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{2060}'..='\u{2064}'
            | '\u{FEFF}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{3164}'
            | '\u{FFA0}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{D}'
            | ' '
            | '\u{85}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}
