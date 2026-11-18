/// Largest envelope or body we will read (SPEC §13.8).
pub const MAX_ENTRY_BYTES: usize = 64 * 1024;

/// Most causal parents one entry may list (SPEC §13.8).
pub const MAX_PARENTS: usize = 16;

/// Longest device label, in characters (SPEC §13.8).
pub const MAX_LABEL_CHARS: usize = 64;

/// Deepest nesting of arrays and maps the decoder accepts.
pub const MAX_CBOR_DEPTH: usize = 16;

/// Longest entry type name, like "post.create".
pub const MAX_TYPE_LEN: usize = 64;
