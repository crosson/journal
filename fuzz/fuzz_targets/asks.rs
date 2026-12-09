#![no_main]
#![forbid(unsafe_code)]

use journal_web::asks::{
    read_admit, read_hand_in, read_join, read_prepare, read_renew, read_renewed, read_signup,
};
use libfuzzer_sys::fuzz_target;

// The gateway's size cap (MAX_WRITE_BYTES) is checked before these run.
fuzz_target!(|data: &[u8]| {
    let _ = read_prepare(data);
    let _ = read_hand_in(data);
    let _ = read_signup(data);
    let _ = read_admit(data);
    let _ = read_join(data);
    let _ = read_renew(data);
    let _ = read_renewed(data);
});
