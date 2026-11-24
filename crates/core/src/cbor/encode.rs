use super::Value;
use crate::error::CborError;

const MAJOR_UINT: u8 = 0;
const MAJOR_NEG: u8 = 1;
const MAJOR_BYTES: u8 = 2;
const MAJOR_TEXT: u8 = 3;
const MAJOR_ARRAY: u8 = 4;
const MAJOR_MAP: u8 = 5;

const FALSE: u8 = 0xf4;
const TRUE: u8 = 0xf5;
const NULL: u8 = 0xf6;

/// Encode a value as canonical CBOR. Map keys are sorted for you.
pub fn encode(value: &Value) -> Result<Vec<u8>, CborError> {
    let mut out = Vec::new();
    write_value(&mut out, value)?;
    Ok(out)
}

fn write_value(out: &mut Vec<u8>, value: &Value) -> Result<(), CborError> {
    match value {
        Value::Uint(n) => write_head(out, MAJOR_UINT, *n),
        Value::Neg(n) => write_head(out, MAJOR_NEG, *n),
        Value::Bytes(bytes) => {
            write_head(out, MAJOR_BYTES, bytes.len() as u64);
            out.extend_from_slice(bytes);
        }
        Value::Text(text) => {
            write_head(out, MAJOR_TEXT, text.len() as u64);
            out.extend_from_slice(text.as_bytes());
        }
        Value::Array(items) => {
            write_head(out, MAJOR_ARRAY, items.len() as u64);
            for item in items {
                write_value(out, item)?;
            }
        }
        Value::Map(pairs) => write_map(out, pairs)?,
        Value::Bool(false) => out.push(FALSE),
        Value::Bool(true) => out.push(TRUE),
        Value::Null => out.push(NULL),
    }
    Ok(())
}

// Canonical maps sort keys by their encoded bytes (RFC 8949 §4.2.1).
fn write_map(out: &mut Vec<u8>, pairs: &[(Value, Value)]) -> Result<(), CborError> {
    let mut encoded = Vec::with_capacity(pairs.len());
    for (key, value) in pairs {
        encoded.push((encode(key)?, encode(value)?));
    }
    encoded.sort();
    for pair in encoded.windows(2) {
        if pair[0].0 == pair[1].0 {
            return Err(CborError::DuplicateKey);
        }
    }
    write_head(out, MAJOR_MAP, encoded.len() as u64);
    for (key, value) in encoded {
        out.extend_from_slice(&key);
        out.extend_from_slice(&value);
    }
    Ok(())
}

fn write_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let high = major << 5;
    if n < 24 {
        out.push(high | n as u8);
    } else if n <= 0xff {
        out.push(high | 24);
        out.push(n as u8);
    } else if n <= 0xffff {
        out.push(high | 25);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else if n <= 0xffff_ffff {
        out.push(high | 26);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(high | 27);
        out.extend_from_slice(&n.to_be_bytes());
    }
}
