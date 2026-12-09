//! Bytes as hex text. One form only: lowercase, no spaces, no `+`, so each
//! value has exactly one way to be written.

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lowercase hex back to bytes. None for anything else.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        out.push(digit(pair[0])? * 16 + digit(pair[1])?);
    }
    Some(out)
}

fn digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_writes() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(from_hex(&to_hex(&bytes)), Some(bytes));
        assert_eq!(from_hex(""), Some(vec![]));
        assert_eq!(from_hex("0aff"), Some(vec![0x0a, 0xff]));
    }

    #[test]
    fn refuses_every_other_form() {
        for bad in [
            "0", "0A", "Ff", " 0a", "0a ", "+b", "+b+b", "zz", "0x0a", "-1", "é0", "0a\n",
        ] {
            assert_eq!(from_hex(bad), None, "{bad:?}");
        }
    }
}
