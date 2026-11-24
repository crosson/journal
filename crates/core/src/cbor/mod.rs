//! A small, strict CBOR codec. It only reads and writes canonical CBOR
//! (RFC 8949 §4.2.1) and never floats, tags, or indefinite lengths.

mod decode;
mod encode;
mod value;

pub use decode::{decode, decode_prefix};
pub use encode::encode;
pub use value::Value;
