use super::{Value, encode};
use crate::error::CborError;
use crate::limits::{MAX_CBOR_DEPTH, MAX_ENTRY_BYTES};

/// Decode exactly one canonical CBOR item. Extra bytes are an error.
pub fn decode(bytes: &[u8]) -> Result<Value, CborError> {
    if bytes.len() > MAX_ENTRY_BYTES {
        return Err(CborError::TooLarge);
    }
    let (value, used) = decode_prefix(bytes)?;
    if used != bytes.len() {
        return Err(CborError::TrailingBytes);
    }
    Ok(value)
}

/// Decode one canonical CBOR item from the start of `bytes`.
/// Returns the value and how many bytes it used. The caller checks size.
pub fn decode_prefix(bytes: &[u8]) -> Result<(Value, usize), CborError> {
    let mut reader = Reader { bytes, pos: 0 };
    let value = reader.read_value(0)?;
    let used = reader.pos;
    // Belt and braces: the bytes must be exactly what we would write.
    if encode(&value)? != bytes[..used] {
        return Err(CborError::NotCanonical);
    }
    Ok((value, used))
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], CborError> {
        let end = self.pos.checked_add(count).ok_or(CborError::Truncated)?;
        let bytes: &'a [u8] = self.bytes;
        let slice = bytes.get(self.pos..end).ok_or(CborError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn read_byte(&mut self) -> Result<u8, CborError> {
        let slice = self.take(1)?;
        slice.first().copied().ok_or(CborError::Truncated)
    }

    fn read_be(&mut self, count: usize) -> Result<u64, CborError> {
        let mut n: u64 = 0;
        for byte in self.take(count)? {
            n = (n << 8) | u64::from(*byte);
        }
        Ok(n)
    }

    /// Read the number that follows the first byte, in shortest form only.
    fn read_argument(&mut self, info: u8) -> Result<u64, CborError> {
        let (n, smallest) = match info {
            0..=23 => return Ok(u64::from(info)),
            24 => (self.read_be(1)?, 24),
            25 => (self.read_be(2)?, 0x100),
            26 => (self.read_be(4)?, 0x1_0000),
            27 => (self.read_be(8)?, 0x1_0000_0000),
            28..=30 => return Err(CborError::ReservedInfo),
            _ => return Err(CborError::IndefiniteLength),
        };
        if n < smallest {
            return Err(CborError::NotShortest);
        }
        Ok(n)
    }

    /// A length must fit in the bytes we still have, so no huge allocations.
    fn checked_len(&self, n: u64) -> Result<usize, CborError> {
        let len = usize::try_from(n).map_err(|_| CborError::TooLong)?;
        if len > self.remaining() {
            return Err(CborError::Truncated);
        }
        Ok(len)
    }

    fn read_value(&mut self, depth: usize) -> Result<Value, CborError> {
        if depth > MAX_CBOR_DEPTH {
            return Err(CborError::TooDeep);
        }
        let first = self.read_byte()?;
        let major = first >> 5;
        let info = first & 0x1f;
        if major == 7 {
            return read_simple(info);
        }
        let n = self.read_argument(info)?;
        match major {
            0 => Ok(Value::Uint(n)),
            1 => Ok(Value::Neg(n)),
            2 => self.read_bytes(n),
            3 => self.read_text(n),
            4 => self.read_array(n, depth),
            5 => self.read_map(n, depth),
            _ => Err(CborError::Tag),
        }
    }

    fn read_bytes(&mut self, n: u64) -> Result<Value, CborError> {
        let len = self.checked_len(n)?;
        Ok(Value::Bytes(self.take(len)?.to_vec()))
    }

    fn read_text(&mut self, n: u64) -> Result<Value, CborError> {
        let len = self.checked_len(n)?;
        let bytes = self.take(len)?.to_vec();
        let text = String::from_utf8(bytes).map_err(|_| CborError::InvalidUtf8)?;
        Ok(Value::Text(text))
    }

    fn read_array(&mut self, n: u64, depth: usize) -> Result<Value, CborError> {
        let count = self.checked_len(n)?;
        let mut items = Vec::new();
        for _ in 0..count {
            items.push(self.read_value(depth + 1)?);
        }
        Ok(Value::Array(items))
    }

    fn read_map(&mut self, n: u64, depth: usize) -> Result<Value, CborError> {
        let count = self.checked_len(n)?;
        let all: &'a [u8] = self.bytes;
        let mut pairs = Vec::new();
        let mut last_key: Option<&'a [u8]> = None;
        for _ in 0..count {
            let start = self.pos;
            let key = self.read_value(depth + 1)?;
            let key_bytes = all.get(start..self.pos).ok_or(CborError::Truncated)?;
            check_key_order(last_key, key_bytes)?;
            last_key = Some(key_bytes);
            let value = self.read_value(depth + 1)?;
            pairs.push((key, value));
        }
        Ok(Value::Map(pairs))
    }
}

fn check_key_order(last: Option<&[u8]>, key: &[u8]) -> Result<(), CborError> {
    let Some(last) = last else {
        return Ok(());
    };
    if last == key {
        return Err(CborError::DuplicateKey);
    }
    if last > key {
        return Err(CborError::UnsortedKeys);
    }
    Ok(())
}

fn read_simple(info: u8) -> Result<Value, CborError> {
    match info {
        20 => Ok(Value::Bool(false)),
        21 => Ok(Value::Bool(true)),
        22 => Ok(Value::Null),
        25..=27 => Err(CborError::Float),
        28..=30 => Err(CborError::ReservedInfo),
        31 => Err(CborError::IndefiniteLength),
        _ => Err(CborError::UnsupportedSimple),
    }
}
