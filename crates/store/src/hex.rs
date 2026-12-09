use journal_core::Id;
use journal_core::hex::to_hex;

/// An Id as lowercase hex, for file names.
pub fn id_to_hex(id: &Id) -> String {
    to_hex(&id.to_bytes())
}
