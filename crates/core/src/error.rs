use std::fmt;

/// Why some bytes are not valid canonical CBOR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CborError {
    TooLarge,
    Truncated,
    TrailingBytes,
    NotShortest,
    IndefiniteLength,
    ReservedInfo,
    Float,
    Tag,
    UnsupportedSimple,
    InvalidUtf8,
    UnsortedKeys,
    DuplicateKey,
    TooDeep,
    TooLong,
    NotCanonical,
}

impl fmt::Display for CborError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            CborError::TooLarge => "data is too large",
            CborError::Truncated => "data ends too soon",
            CborError::TrailingBytes => "extra bytes after the data",
            CborError::NotShortest => "number not in its shortest form",
            CborError::IndefiniteLength => "indefinite length is not allowed",
            CborError::ReservedInfo => "reserved CBOR value",
            CborError::Float => "floats are not allowed",
            CborError::Tag => "CBOR tags are not allowed",
            CborError::UnsupportedSimple => "unsupported simple value",
            CborError::InvalidUtf8 => "text is not valid UTF-8",
            CborError::UnsortedKeys => "map keys are not sorted",
            CborError::DuplicateKey => "map has a repeated key",
            CborError::TooDeep => "data is nested too deeply",
            CborError::TooLong => "length is too long",
            CborError::NotCanonical => "data is not in canonical form",
        };
        f.write_str(text)
    }
}

impl std::error::Error for CborError {}

/// Why an envelope or body is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryError {
    Cbor(CborError),
    TooLarge,
    NotAMap,
    UnknownField(u64),
    MissingField(u64),
    WrongType(u64),
    UnknownVersion,
    UnknownSigAlg,
    UnknownHashAlg,
    BadIdLength,
    BadKeyLength,
    BadSignatureLength,
    BadPublicKey,
    BadSignature,
    BadType,
    BadSequence,
    LogShouldBeNull,
    LogIsNull,
    AuthorShouldBeNull,
    AuthorIsNull,
    TooManyParents,
    DuplicateParent,
    SignerMismatch,
    BodyHashMismatch,
    BodyLenMismatch,
    BadBodyLen,
    NoBodyExpected,
    FactsNotAMap,
    ContentNotAMap,
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntryError::Cbor(inner) => write!(f, "bad encoding: {inner}"),
            EntryError::TooLarge => f.write_str("entry is too large"),
            EntryError::NotAMap => f.write_str("entry is not a map"),
            EntryError::UnknownField(key) => write!(f, "unknown field {key}"),
            EntryError::MissingField(key) => write!(f, "missing field {key}"),
            EntryError::WrongType(key) => write!(f, "field {key} has the wrong type"),
            EntryError::UnknownVersion => f.write_str("unknown envelope version"),
            EntryError::UnknownSigAlg => f.write_str("unknown signature algorithm"),
            EntryError::UnknownHashAlg => f.write_str("unknown hash algorithm"),
            EntryError::BadIdLength => f.write_str("id has the wrong length"),
            EntryError::BadKeyLength => f.write_str("key has the wrong length"),
            EntryError::BadSignatureLength => f.write_str("signature has the wrong length"),
            EntryError::BadPublicKey => f.write_str("public key is not valid"),
            EntryError::BadSignature => f.write_str("signature does not match"),
            EntryError::BadType => f.write_str("entry type name is not valid"),
            EntryError::BadSequence => f.write_str("sequence number and prev do not agree"),
            EntryError::LogShouldBeNull => f.write_str("first entry must not name a log"),
            EntryError::LogIsNull => f.write_str("entry must name its log"),
            EntryError::AuthorShouldBeNull => f.write_str("inception must not name an author"),
            EntryError::AuthorIsNull => f.write_str("entry must name its author"),
            EntryError::TooManyParents => f.write_str("too many parents"),
            EntryError::DuplicateParent => f.write_str("a parent is listed twice"),
            EntryError::SignerMismatch => f.write_str("signer does not match the key"),
            EntryError::BodyHashMismatch => f.write_str("body does not match its hash"),
            EntryError::BodyLenMismatch => f.write_str("body length does not match"),
            EntryError::BadBodyLen => f.write_str("body length and body hash do not agree"),
            EntryError::NoBodyExpected => f.write_str("this entry has no body"),
            EntryError::FactsNotAMap => f.write_str("facts are not a map"),
            EntryError::ContentNotAMap => f.write_str("body content is not a map"),
        }
    }
}

impl std::error::Error for EntryError {}

/// Why an identity log entry is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityError {
    Entry(EntryError),
    NotAnIdentityType,
    UnknownTypeVersion,
    BodyRequired,
    BodyNotAllowed,
    SignerNotRoot,
    InceptionNotFirst,
    UnknownKind,
    UnknownAction,
    BadActions,
    ActionNotAllowedForKind,
    BadJournals,
    BadLabel,
    CertAlreadyExpired,
    NoInception,
    WrongLog,
    WrongAuthor,
    WrongSigner,
    BadSequence,
    TimeWentBack,
    UnknownCert,
    CertAlreadyRevoked,
    LostToRotation,
    NoCertForDevice,
    ActionNotGranted,
    JournalNotCovered,
    CertExpired,
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            IdentityError::Entry(inner) => return write!(f, "{inner}"),
            IdentityError::NotAnIdentityType => "not an identity entry type",
            IdentityError::UnknownTypeVersion => "unknown identity entry version",
            IdentityError::BodyRequired => "this entry needs a body",
            IdentityError::BodyNotAllowed => "this entry must not have a body",
            IdentityError::SignerNotRoot => "inception must be signed by its own root key",
            IdentityError::InceptionNotFirst => "inception must be the first entry",
            IdentityError::UnknownKind => "unknown device kind",
            IdentityError::UnknownAction => "unknown action",
            IdentityError::BadActions => "actions must be a list with no repeats",
            IdentityError::ActionNotAllowedForKind => "this device kind may not have that action",
            IdentityError::BadJournals => "journals must be \"*\" or a list with no repeats",
            IdentityError::BadLabel => "label is too long or has control characters",
            IdentityError::CertAlreadyExpired => "cert expires before it was made",
            IdentityError::NoInception => "the identity's inception is missing",
            IdentityError::WrongLog => "entry belongs to another log",
            IdentityError::WrongAuthor => "entry names another author",
            IdentityError::WrongSigner => "entry is not signed by the right root key",
            IdentityError::BadSequence => "sequence number does not follow the previous entry",
            IdentityError::TimeWentBack => "entry time is before the previous entry",
            IdentityError::UnknownCert => "revoked cert is not in this log",
            IdentityError::CertAlreadyRevoked => "cert is already revoked",
            IdentityError::LostToRotation => "a rotation took this slot",
            IdentityError::NoCertForDevice => "this device has no cert from this identity",
            IdentityError::ActionNotGranted => "this device may not do that",
            IdentityError::JournalNotCovered => "this device may not act in this journal",
            IdentityError::CertExpired => "this device's cert has expired",
        };
        f.write_str(text)
    }
}

impl std::error::Error for IdentityError {}

impl From<EntryError> for IdentityError {
    fn from(inner: EntryError) -> Self {
        IdentityError::Entry(inner)
    }
}

/// Why a seed phrase could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedError {
    /// How many words were given. We need exactly 24.
    WrongWordCount(usize),
    /// Which word is not in the list, counting from 1.
    UnknownWord(usize),
    /// The words are all real, but one is wrong or out of order.
    BadChecksum,
}

impl fmt::Display for SeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SeedError::WrongWordCount(count) => write!(f, "need 24 words, got {count}"),
            SeedError::UnknownWord(position) => write!(f, "word {position} is not in the list"),
            SeedError::BadChecksum => f.write_str("a word is wrong or out of order"),
        }
    }
}

impl std::error::Error for SeedError {}

impl From<CborError> for EntryError {
    fn from(inner: CborError) -> Self {
        EntryError::Cbor(inner)
    }
}

/// Why a journal entry is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalError {
    Entry(EntryError),
    NotAJournalType,
    UnknownTypeVersion,
    BodyRequired,
    BodyNotAllowed,
    GenesisNotFirst,
    NoAdmins,
    TooManyAdmins,
    RepeatedAdmin,
    FounderNotAdmin,
    BadSplit,
    UnknownParentKind,
    UnknownVisibility,
    UnknownAdmission,
    UnknownImages,
    UnknownPostRights,
    KnobOutOfRange(u64),
    OpenWhilePrivate,
    VisibilityIsFixed,
    ImagesNeedProtocol,
    NothingChanged,
    NeedsNewerProtocol,
    NoGenesis,
    WrongLog,
    BadText(u64, TextError),
    BadOrder,
    BadVolume,
    BadUses,
    InviteHalfMissing,
    NotMember,
    AlreadyMember,
    OverQuota,
    UnknownInvite,
    BadInviteSig,
    InviteUsedUp,
    NotJoinable,
    UnknownTarget,
    UnknownReason,
    UnknownSweep,
    BadCut,
    ReasonRequired,
    TargetNotMember,
    HoldsRole,
    RejoinNeedsInvite,
    InviteRevoked,
    UnknownPost,
    TopicArchived,
    ModsOnlyTopic,
    TooBig,
    NotAuthor,
    NotOriginal,
    Deleted,
    GenesisBodyMissing,
    BadBody,
    TitleOnComment,
    OnProbation,
    BadPosition,
    Locked,
    NotMod,
    NothingToPrune,
    UnknownRole,
    BadNonce,
    BadApprovals,
    QuorumNeeded,
    QuorumNotAllowed,
    NoSuchRole,
    Device(IdentityError),
    FounderIdentityMissing,
    NotEnoughApprovals,
    ApproverIdentityMissing,
    Replayed,
    /// A proposal names an action that takes no quorum, or has approvals in it.
    NotAQuorumAction,
    /// An approve or cancel names something that isn't a proposal it has seen.
    NotAProposal,
    ProposalCancelled,
    NotProposer,
    /// A proposal's or approve's own approval isn't by its signer, or doesn't verify.
    BadOwnApproval,
    BadChain,
    PrevNotInPast,
    PrevVoid,
    BadIdList(u64),
    NoParents,
    NotAdmin,
    ProtocolNotNext,
    ParentHistoryMissing,
    SplitNotPlaced,
    SplitOutsideParent,
    ForkMustBePrivate,
    ForkTooDeep,
    LinksOutsideFork,
    InheritedInvite,
    JournalArchived,
    BadFinalHeads,
    FinalHeadsNotSeen,
    SnapshotMissing,
    BadSnapshot,
    SnapshotWithoutSuccessor,
    SnapshotOutOfPlace,
    SnapshotNotSeen,
    UnknownTopic,
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            JournalError::Entry(inner) => return write!(f, "{inner}"),
            JournalError::KnobOutOfRange(key) => return write!(f, "knob {key} is out of range"),
            JournalError::BadText(key, problem) => return write!(f, "field {key}: {problem}"),
            JournalError::Device(inner) => return write!(f, "signer not allowed: {inner}"),
            JournalError::BadIdList(key) => {
                return write!(f, "field {key}: too many, or one is listed twice");
            }
            JournalError::NotAJournalType => "not a journal entry type",
            JournalError::UnknownTypeVersion => "unknown journal entry version",
            JournalError::BodyRequired => "this entry needs a body",
            JournalError::BodyNotAllowed => "this entry must not have a body",
            JournalError::GenesisNotFirst => "genesis must be the first entry",
            JournalError::NoAdmins => "a journal needs at least one admin",
            JournalError::TooManyAdmins => "too many admins",
            JournalError::RepeatedAdmin => "an admin is listed twice",
            JournalError::FounderNotAdmin => "the founder must be an admin",
            JournalError::BadSplit => "split must list 1 to 16 entries with no repeats",
            JournalError::UnknownParentKind => "parent kind must be fork or successor",
            JournalError::UnknownVisibility => "unknown visibility",
            JournalError::UnknownAdmission => "unknown admission mode",
            JournalError::UnknownImages => "unknown image setting",
            JournalError::UnknownPostRights => "unknown post rights",
            JournalError::OpenWhilePrivate => "a private journal can't be open",
            JournalError::VisibilityIsFixed => "visibility can only be set in genesis",
            JournalError::ImagesNeedProtocol => "image setting needs protocol level 2",
            JournalError::NothingChanged => "this entry changes nothing",
            JournalError::NeedsNewerProtocol => "this journal needs a newer version",
            JournalError::NoGenesis => "the journal's genesis is missing",
            JournalError::BadOrder => "topic order must be a small number",
            JournalError::BadVolume => "volume must be 2 or more, and only on a new volume",
            JournalError::BadUses => "invite uses must be 1 to 65535",
            JournalError::InviteHalfMissing => "invite and invite signature go together",
            JournalError::NotMember => "only a member may do this",
            JournalError::AlreadyMember => "already a member",
            JournalError::OverQuota => "not enough invite seats left",
            JournalError::UnknownInvite => "invite is not in this entry's past",
            JournalError::BadInviteSig => "invite signature does not match",
            JournalError::InviteUsedUp => "invite has no uses left",
            JournalError::NotJoinable => "this journal does not take join requests",
            JournalError::UnknownTarget => "nothing to approve there",
            JournalError::UnknownReason => "unknown reason code",
            JournalError::UnknownSweep => "sweep must be none, hide, or prune",
            JournalError::BadCut => "cut must list each device once",
            JournalError::ReasonRequired => "a mod must give a reason",
            JournalError::TargetNotMember => "target is not a member",
            JournalError::HoldsRole => "remove their role first",
            JournalError::RejoinNeedsInvite => "coming back needs a new invite",
            JournalError::InviteRevoked => "invite was revoked",
            JournalError::UnknownPost => "post is not in this entry's past",
            JournalError::TopicArchived => "topic is archived",
            JournalError::ModsOnlyTopic => "only mods may post in this topic",
            JournalError::TooBig => "too big for this journal",
            JournalError::NotAuthor => "only the author may do this",
            JournalError::NotOriginal => "target must be the original post or comment",
            JournalError::Deleted => "it was deleted",
            JournalError::GenesisBodyMissing => "the genesis body has not arrived yet",
            JournalError::BadBody => "the body breaks the rules",
            JournalError::TitleOnComment => "only edits of posts may change the title",
            JournalError::OnProbation => "not while on probation",
            JournalError::BadPosition => "pin position must be a small number or null",
            JournalError::Locked => "post is locked",
            JournalError::NotMod => "only a mod may do this",
            JournalError::NothingToPrune => "only posts, comments, and mod notes can be pruned",
            JournalError::UnknownRole => "role must be admin or mod",
            JournalError::BadNonce => "nonce must be 16 bytes",
            JournalError::BadApprovals => "approvals must be a list of admin, signer, signature",
            JournalError::QuorumNeeded => "admin changes need a nonce and approvals",
            JournalError::QuorumNotAllowed => "only admin changes take a nonce and approvals",
            JournalError::NoSuchRole => "they do not hold that role",
            JournalError::FounderIdentityMissing => {
                "the founder's identity log has not arrived yet"
            }
            JournalError::NotEnoughApprovals => "not enough admins agreed",
            JournalError::ApproverIdentityMissing => {
                "an approver's identity log has not arrived yet"
            }
            JournalError::Replayed => "this exact action was already done; it needs a new nonce",
            JournalError::NotAQuorumAction => {
                "a proposal must be an admin change or an archive, with no approvals"
            }
            JournalError::NotAProposal => "that is not a proposal this entry has seen",
            JournalError::ProposalCancelled => "this proposal was cancelled",
            JournalError::NotProposer => "only the admin who proposed it may cancel it",
            JournalError::BadOwnApproval => {
                "the approval must be signed by this entry's own signer"
            }
            JournalError::BadChain => {
                "sequence number does not follow this device's previous entry"
            }
            JournalError::PrevNotInPast => "this device's previous entry is not in its past",
            JournalError::PrevVoid => "this device's previous entry is void",
            JournalError::WrongLog => "entry belongs to another journal",
            JournalError::NoParents => "entry must list at least one parent",
            JournalError::NotAdmin => "only an admin may do this",
            JournalError::ProtocolNotNext => "protocol may only go up by one",
            JournalError::UnknownTopic => "topic is not in this entry's past",
            JournalError::ParentHistoryMissing => {
                "the parent journal's history up to the split has not arrived yet"
            }
            JournalError::SplitNotPlaced => "a split entry has no verdict in the parent journal",
            JournalError::SplitOutsideParent => "a split entry is not from the parent journal",
            JournalError::ForkMustBePrivate => "a fork of a private journal must be private",
            JournalError::ForkTooDeep => "too many forks of forks",
            JournalError::LinksOutsideFork => {
                "a fork's entries may only link to the fork's entries"
            }
            JournalError::InheritedInvite => "invites made before a fork don't work in it",
            JournalError::JournalArchived => "this journal is archived; nothing new counts",
            JournalError::BadFinalHeads => "final heads must list 1 to 16 entries with no repeats",
            JournalError::FinalHeadsNotSeen => "an archive must have seen its final heads",
            JournalError::SnapshotMissing => "the successor's snapshot has not all arrived yet",
            JournalError::BadSnapshot => "the successor's snapshot is not well formed",
            JournalError::SnapshotWithoutSuccessor => {
                "an archive names a snapshot but no successor"
            }
            JournalError::SnapshotOutOfPlace => {
                "a snapshot comes only right after a successor's genesis"
            }
            JournalError::SnapshotNotSeen => "entries in a successor must come after its snapshot",
        };
        f.write_str(text)
    }
}

impl std::error::Error for JournalError {}

impl From<EntryError> for JournalError {
    fn from(inner: EntryError) -> Self {
        JournalError::Entry(inner)
    }
}

/// Why some text breaks the text rules (SPEC §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    TooLong,
    Blank,
    ControlCharacter,
    InvisibleCharacter,
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            TextError::TooLong => "text is too long",
            TextError::Blank => "text is blank",
            TextError::ControlCharacter => "text has a control character",
            TextError::InvisibleCharacter => "text has an invisible or direction character",
        };
        f.write_str(text)
    }
}

impl std::error::Error for TextError {}
