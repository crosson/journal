#![no_main]
#![forbid(unsafe_code)]

use journal_core::identity::build_identity;
use journal_store::JournalFile;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok((entries, end)) = JournalFile::read_bytes(data) else {
        return;
    };
    // The part kept is the header and these entries, byte for byte.
    let mut again = data[..6].to_vec();
    for entry in &entries {
        let bytes = entry.to_bytes();
        again.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        again.extend_from_slice(&bytes);
    }
    assert_eq!(again.as_slice(), &data[..end as usize]);
    // An identity log is a journal file read this way.
    if let Some(first) = entries.first() {
        let _ = build_identity(&first.id, &entries);
    }
});
