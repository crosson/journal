use journal_core::Id;

/// An Id as lowercase hex, for file names.
pub fn id_to_hex(id: &Id) -> String {
    id.to_bytes().iter().map(|b| format!("{b:02x}")).collect()
}
