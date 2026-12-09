#![no_main]
#![forbid(unsafe_code)]

use journal_core::Id;
use journal_sync::reconcile::{Initiator, Responder};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let items: Vec<(u64, Id)> = (0u64..64)
        .map(|n| (n * 31, Id::hash_of(&n.to_be_bytes())))
        .collect();
    // Whatever a peer sends, both sides must answer with an error or a
    // reply, never a crash.
    if let Ok(mut responder) = Responder::new(&items) {
        let _ = responder.answer(data);
    }
    if let Ok((mut initiator, _)) = Initiator::start(&items) {
        if initiator.step(data).is_ok() {
            let _ = initiator.need();
            let _ = initiator.have();
        }
    }
});
