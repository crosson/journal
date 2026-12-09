#![no_main]
#![forbid(unsafe_code)]

use journal_sync::wire::{decode_message, encode_frame, frame_len};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(prefix) = data.first_chunk::<4>() {
        let _ = frame_len(*prefix);
    }
    // Anything we accept must encode back to the very same bytes, and so
    // must keep every cap.
    if let Ok(message) = decode_message(data) {
        let frame = encode_frame(&message).ok();
        assert_eq!(frame.as_deref().map(|f| &f[4..]), Some(data));
    }
});
