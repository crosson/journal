#![no_main]

use journal_core::cbor::{decode, encode};
use journal_core::{Body, open_envelope};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Anything the decoder accepts must re-encode to the same bytes.
    if let Ok(value) = decode(data) {
        assert_eq!(encode(&value).ok().as_deref(), Some(data));
    }
    let _ = open_envelope(data);
    let _ = Body::decode(data);
});
