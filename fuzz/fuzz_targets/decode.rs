#![no_main]
#![forbid(unsafe_code)]

use journal_core::cbor::{decode, encode};
use journal_core::identity::read_identity_facts;
use journal_core::{Body, open_envelope};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Anything the decoder accepts must re-encode to the same bytes.
    if let Ok(value) = decode(data) {
        assert_eq!(encode(&value).ok().as_deref(), Some(data));
    }
    if let Ok(signed) = open_envelope(data) {
        let _ = read_identity_facts(&signed.envelope);
    }
    let _ = Body::decode(data);
});
