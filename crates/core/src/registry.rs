//! Small integer keys used on the wire in place of field names (SPEC §13.1).
//! Never change or reuse a number once entries exist.

/// Envelope version this code writes and reads.
pub const ENVELOPE_V1: u16 = 1;

/// Hash tag byte at the start of every Id. Zero is never valid.
pub const HASH_BLAKE3: u8 = 1;

/// Signature algorithm number in the envelope `alg` field.
pub const SIG_ED25519: u8 = 1;

/// Label signed before every entry Id (SPEC §13.1 signing labels).
pub const LABEL_ENTRY: &[u8] = b"jrnl entry v1";

/// BLAKE3 derive_key context for root keys (SPEC §4.1). Never change it.
pub const CONTEXT_ROOT_KEY: &str = "jrnl root key v1";

/// Label hashed before a next root public key (SPEC §4.1).
pub const LABEL_NEXT_ROOT: &[u8] = b"jrnl next root v1";

/// BLAKE3 derive_key context that turns an invite secret into a key (SPEC §6.6).
pub const CONTEXT_INVITE_KEY: &str = "jrnl invite key v1";

/// Label signed by an invite key in `member.admit` (SPEC §13.1).
pub const LABEL_INVITE: &[u8] = b"jrnl invite v1";
/// Private journal login (SPEC §14.7).
pub const LABEL_CHALLENGE: &[u8] = b"jrnl challenge v1";

/// Label signed by an admin's device in a quorum approval (SPEC §13.1).
pub const LABEL_APPROVAL: &[u8] = b"jrnl approval v1";

/// The entry that starts a journal. Its hash is the journal ID.
pub const JOURNAL_GENESIS: &str = "journal.genesis";
pub const JOURNAL_KNOBS: &str = "journal.knobs";
pub const TOPIC_CREATE: &str = "topic.create";
pub const TOPIC_UPDATE: &str = "topic.update";
pub const INVITE_CREATE: &str = "invite.create";
pub const MEMBER_ADMIT: &str = "member.admit";
pub const MOD_APPROVE: &str = "mod.approve";
pub const INVITE_REVOKE: &str = "invite.revoke";
pub const MEMBER_REVOKE: &str = "member.revoke";
pub const MEMBER_LEAVE: &str = "member.leave";
pub const POST_CREATE: &str = "post.create";
pub const COMMENT_CREATE: &str = "comment.create";
pub const CONTENT_EDIT: &str = "content.edit";
pub const STAR_SET: &str = "star.set";
pub const CONTENT_DELETE: &str = "content.delete";
pub const MOD_PIN: &str = "mod.pin";
pub const MOD_LOCK: &str = "mod.lock";
pub const MOD_MOVE: &str = "mod.move";
pub const MOD_HIDE: &str = "mod.hide";
pub const MOD_PRUNE: &str = "mod.prune";
pub const ROLE_GRANT: &str = "role.grant";
pub const ROLE_REVOKE: &str = "role.revoke";
pub const JOURNAL_ARCHIVE: &str = "journal.archive";
pub const JOURNAL_SNAPSHOT: &str = "journal.snapshot";
pub const QUORUM_PROPOSE: &str = "quorum.propose";
pub const QUORUM_APPROVE: &str = "quorum.approve";
pub const QUORUM_CANCEL: &str = "quorum.cancel";

/// Highest journal feature level this code knows (SPEC §13.4, §13.5).
pub const PROTOCOL_LEVEL: u16 = 2;

/// The entry that starts an identity. Its hash is the identity ID.
pub const ID_INCEPTION: &str = "id.inception";
pub const ID_ROTATE: &str = "id.rotate";
pub const ID_RETIRE: &str = "id.retire";
pub const ID_DEVICE_CERT: &str = "id.device_cert";
pub const ID_DEVICE_REVOKE: &str = "id.device_revoke";
pub const ID_PROFILE: &str = "id.profile";

pub mod envelope_key {
    pub const V: u64 = 0;
    pub const LOG: u64 = 1;
    pub const TYPE: u64 = 2;
    pub const TV: u64 = 3;
    pub const AUTHOR: u64 = 4;
    pub const SIGNER: u64 = 5;
    pub const ALG: u64 = 6;
    pub const SEQ: u64 = 7;
    pub const PREV: u64 = 8;
    pub const PARENTS: u64 = 9;
    pub const TS: u64 = 10;
    pub const BODY_HASH: u64 = 11;
    pub const FACTS: u64 = 12;
    pub const BODY_LEN: u64 = 13;
    pub const ALL: [u64; 14] = [
        V, LOG, TYPE, TV, AUTHOR, SIGNER, ALG, SEQ, PREV, PARENTS, TS, BODY_HASH, FACTS, BODY_LEN,
    ];
}

// Fact keys for each identity entry type (SPEC §13.2).

pub mod inception_key {
    pub const ROOT_PUB: u64 = 0;
    pub const NEXT_ROOT_HASH: u64 = 1;
}

pub mod rotate_key {
    pub const NEW_ROOT_PUB: u64 = 0;
    pub const NEXT_ROOT_HASH: u64 = 1;
}

pub mod retire_key {
    pub const CUT: u64 = 0;
}

pub mod device_cert_key {
    pub const DEVICE_PUB: u64 = 0;
    pub const KIND: u64 = 1;
    pub const LABEL: u64 = 2;
    pub const JOURNALS: u64 = 3;
    pub const ACTIONS: u64 = 4;
    pub const EXPIRES: u64 = 5;
}

pub mod device_revoke_key {
    pub const CERT: u64 = 0;
    pub const CUT: u64 = 1;
}

// Fact keys for journal entry types (SPEC §13.3, §13.4).

pub mod genesis_key {
    pub const ADMINS: u64 = 0;
    pub const KNOBS: u64 = 1;
    pub const PARENT: u64 = 2;
}

pub mod parent_key {
    pub const JOURNAL: u64 = 0;
    pub const SPLIT: u64 = 1;
    pub const KIND: u64 = 2;
}

pub mod knob_key {
    pub const PROTOCOL: u64 = 0;
    pub const VISIBILITY: u64 = 1;
    pub const ADMISSION: u64 = 2;
    pub const INVITE_QUOTA: u64 = 3;
    pub const PROBATION_POSTS: u64 = 4;
    pub const PROBATION_APPROVAL: u64 = 5;
    pub const POST_MAX_BYTES: u64 = 6;
    pub const ARCHIVE_WARN_BYTES: u64 = 7;
    pub const IMAGES: u64 = 8;
}

pub mod journal_knobs_key {
    pub const KNOBS: u64 = 0;
}

pub mod topic_create_key {
    pub const POST_RIGHTS: u64 = 0;
}

pub mod topic_update_key {
    pub const TOPIC: u64 = 0;
    pub const POST_RIGHTS: u64 = 1;
    pub const ARCHIVED: u64 = 2;
}

pub mod invite_create_key {
    pub const INVITE_PUB: u64 = 0;
    pub const USES: u64 = 1;
}

pub mod member_admit_key {
    pub const INVITE: u64 = 0;
    pub const INVITE_SIG: u64 = 1;
}

pub mod invite_revoke_key {
    pub const INVITE: u64 = 0;
    pub const REASON_CODE: u64 = 1;
}

pub mod member_revoke_key {
    pub const TARGET: u64 = 0;
    pub const REASON_CODE: u64 = 1;
    pub const SWEEP: u64 = 2;
    pub const BRANCH: u64 = 3;
}

pub mod member_leave_key {
    pub const DELETE_CONTENT: u64 = 0;
    pub const CUT: u64 = 1;
}

/// One item in a `member.leave` cut.
pub mod leave_cut_key {
    pub const SIGNER: u64 = 0;
    pub const SEQ: u64 = 1;
}

pub mod post_create_key {
    pub const TOPIC: u64 = 0;
}

pub mod comment_create_key {
    pub const POST: u64 = 0;
}

pub mod content_edit_key {
    pub const TARGET: u64 = 0;
}

pub mod star_set_key {
    pub const POST: u64 = 0;
    pub const ON: u64 = 1;
}

pub mod content_delete_key {
    pub const TARGET: u64 = 0;
}

pub mod mod_pin_key {
    pub const POST: u64 = 0;
    pub const POSITION: u64 = 1;
    pub const REASON_CODE: u64 = 2;
}

pub mod mod_lock_key {
    pub const POST: u64 = 0;
    pub const LOCKED: u64 = 1;
    pub const REASON_CODE: u64 = 2;
}

pub mod mod_move_key {
    pub const POST: u64 = 0;
    pub const TO_TOPIC: u64 = 1;
    pub const REASON_CODE: u64 = 2;
}

pub mod mod_hide_key {
    pub const TARGET: u64 = 0;
    pub const HIDDEN: u64 = 1;
    pub const REASON_CODE: u64 = 2;
}

pub mod mod_prune_key {
    pub const TARGET: u64 = 0;
    pub const REASON_CODE: u64 = 1;
}

pub mod role_grant_key {
    pub const TARGET: u64 = 0;
    pub const ROLE: u64 = 1;
    pub const NONCE: u64 = 2;
    pub const APPROVALS: u64 = 3;
}

pub mod role_revoke_key {
    pub const TARGET: u64 = 0;
    pub const ROLE: u64 = 1;
    pub const REASON_CODE: u64 = 2;
    pub const NONCE: u64 = 3;
    pub const APPROVALS: u64 = 4;
}

pub mod journal_archive_key {
    pub const SUCCESSOR: u64 = 0;
    pub const FINAL_HEADS: u64 = 1;
    pub const NONCE: u64 = 2;
    pub const APPROVALS: u64 = 3;
    pub const SNAPSHOT: u64 = 4;
}

pub mod journal_snapshot_key {
    pub const PART: u64 = 0;
    pub const OF: u64 = 1;
    pub const MODS: u64 = 2;
    pub const MEMBERS: u64 = 3;
    pub const PINNED: u64 = 4;
    pub const CARRIED: u64 = 5;
}

/// One member in a snapshot (SPEC §7.3).
pub mod snapshot_member_key {
    pub const IDENTITY: u64 = 0;
    pub const INVITED_BY: u64 = 1;
    /// Posts they still need to graduate; absent if not on probation.
    pub const NEEDS: u64 = 2;
}

/// One pinned post in a snapshot.
pub mod snapshot_pin_key {
    pub const POST: u64 = 0;
    pub const POSITION: u64 = 1;
}

/// One admin's approval inside a quorum action (SPEC §6.9).
pub mod approval_key {
    pub const ADMIN: u64 = 0;
    pub const SIGNER: u64 = 1;
    pub const SIG: u64 = 2;
}

pub mod quorum_propose_key {
    pub const ACTION: u64 = 0;
    pub const FACTS: u64 = 1;
    /// The proposer's own approval: `signer` and `sig` (approval_key).
    pub const APPROVAL: u64 = 2;
}

pub mod quorum_approve_key {
    pub const PROPOSAL: u64 = 0;
    pub const APPROVAL: u64 = 1;
}

pub mod quorum_cancel_key {
    pub const PROPOSAL: u64 = 0;
}

pub mod mod_approve_key {
    pub const TARGET: u64 = 0;
}

// Word keys inside a body's `content` (SPEC §13.3).

pub mod journal_words_key {
    pub const NAME: u64 = 0;
    pub const DESCRIPTION: u64 = 1;
    /// Successors only, 2 or more (SPEC §7.2).
    pub const VOLUME: u64 = 2;
}

pub mod topic_words_key {
    pub const TITLE: u64 = 0;
    pub const DESCRIPTION: u64 = 1;
    pub const ORDER: u64 = 2;
}

pub mod post_words_key {
    pub const TITLE: u64 = 0;
    pub const BODY: u64 = 1;
    pub const MENTIONS: u64 = 2;
}

pub mod comment_words_key {
    pub const BODY: u64 = 0;
    pub const QUOTES: u64 = 1;
    pub const MENTIONS: u64 = 2;
}

pub mod edit_words_key {
    pub const TITLE: u64 = 0;
    pub const BODY: u64 = 1;
    pub const MENTIONS: u64 = 2;
}

/// Words in an `id.profile` body (SPEC §13.2).
pub mod profile_words_key {
    pub const DISPLAY_NAME: u64 = 0;
    pub const BIO: u64 = 1;
}

pub mod mod_words_key {
    pub const NOTE: u64 = 0;
}

pub mod body_key {
    pub const NONCE: u64 = 0;
    pub const CONTENT: u64 = 1;
    pub const ALL: [u64; 2] = [NONCE, CONTENT];
}
