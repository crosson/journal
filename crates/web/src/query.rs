//! Reading and writing the words in a web address, like "?q=two+words".

/// What a form sent, as text. Control characters become spaces, so they
/// can't reach the search or the page.
pub fn decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        match (first, hex_byte(after)) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &after[2..];
                continue;
            }
            (b'+', _) => bytes.push(b' '),
            (other, _) => bytes.push(*other),
        }
        rest = after;
    }
    String::from_utf8_lossy(&bytes)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The byte two hex digits stand for, if there are two.
fn hex_byte(bytes: &[u8]) -> Option<u8> {
    let high = char::from(*bytes.first()?).to_digit(16)?;
    let low = char::from(*bytes.get(1)?).to_digit(16)?;
    u8::try_from(high * 16 + low).ok()
}

/// Text ready for a link: only letters, digits, and % codes.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => out.push(char::from(byte)),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_what_forms_send() {
        assert_eq!(decode("two+words"), "two words");
        assert_eq!(decode("caf%C3%A9%21"), "café!");
        assert_eq!(decode("1%2B1"), "1+1");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz%4"), "%zz%4");
        assert_eq!(decode("a%00b%02c%0Ad"), "a b c d");
        assert_eq!(decode("%FF"), "\u{FFFD}");
        assert_eq!(decode("%é"), "%é");
    }

    #[test]
    fn what_is_encoded_reads_back() {
        for text in ["", "a b&c=d", "\"<é>'", "100% + 1"] {
            let encoded = encode(text);
            assert_eq!(decode(&encoded), text);
            assert!(!encoded.contains(['&', '"', '<', '+', ' ']));
        }
    }
}
