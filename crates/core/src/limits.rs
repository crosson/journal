/// Largest envelope or body we will read (SPEC §13.8).
pub const MAX_ENTRY_BYTES: usize = 64 * 1024;

/// Most causal parents one entry may list (SPEC §13.8).
pub const MAX_PARENTS: usize = 16;

/// Most parts in one successor's snapshot (SPEC §7.3).
pub const MAX_SNAPSHOT_PARTS: u16 = 64;

/// Longest device label, in characters (SPEC §13.8).
pub const MAX_LABEL_CHARS: usize = 64;

/// Deepest nesting of arrays and maps the decoder accepts.
pub const MAX_CBOR_DEPTH: usize = 16;

/// Longest entry type name, like "post.create".
pub const MAX_TYPE_LEN: usize = 64;

/// Most admins one journal may have (SPEC §13.8).
pub const MAX_ADMINS: usize = 16;

/// Largest `post_max_bytes` knob (SPEC §13.4).
pub const MAX_POST_BYTES: u32 = 64 * 1024;

/// Largest `invite_quota` knob (SPEC §13.4).
pub const MAX_INVITE_QUOTA: u16 = 255;

/// Largest `probation_posts` knob (SPEC §13.4).
pub const MAX_PROBATION_POSTS: u16 = 50;

/// Longest journal name, in code points (SPEC §13.8).
pub const MAX_JOURNAL_NAME_CHARS: usize = 64;

/// Longest journal or topic description, in code points (SPEC §13.8).
pub const MAX_DESCRIPTION_CHARS: usize = 500;

/// A person's display name and bio (SPEC §13.2).
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;
pub const MAX_BIO_CHARS: usize = 500;

/// Largest profile body we take in: the words above, with room to spare.
pub const MAX_PROFILE_BODY_BYTES: usize = 4096;

/// Longest topic title, in code points (SPEC §13.8).
pub const MAX_TOPIC_TITLE_CHARS: usize = 100;

/// Longest mod note, in code points (SPEC §13.8).
pub const MAX_NOTE_CHARS: usize = 500;

/// Longest post title, in code points (SPEC §13.3).
pub const MAX_POST_TITLE_CHARS: usize = 200;

/// Most mentions in one entry (SPEC §13.8).
pub const MAX_MENTIONS: usize = 10;

/// Most quotes in one comment (SPEC §13.8).
pub const MAX_QUOTES: usize = 10;
