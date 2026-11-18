//! Reading and checking the facts of genesis, knob, and topic entries (SPEC §13.3).

use crate::cbor::Value;
use crate::envelope::Envelope;
use crate::error::{EntryError, JournalError};
use crate::fields::{field, get_id, get_id_list, get_text, id_value, optional_bool, optional_text};
use crate::id::Id;
use crate::journal::knobs::{KnobChanges, Knobs};
use crate::journal::member_facts::{
    InviteProof, LeaveCut, approve_value, invite_create_value, invite_revoke_value,
    member_admit_value, member_leave_value, member_revoke_value, read_approve_target,
    read_invite_proof, read_invite_pub, read_invite_revoke, read_member_leave, read_member_revoke,
    read_uses,
};
use crate::journal::reason::{ReasonCode, Sweep};
use crate::keys::PublicKey;
use crate::limits::MAX_ADMINS;
use crate::registry::{
    INVITE_CREATE, INVITE_REVOKE, JOURNAL_GENESIS, JOURNAL_KNOBS, MEMBER_ADMIT, MEMBER_LEAVE,
    MEMBER_REVOKE, MOD_APPROVE, TOPIC_CREATE, TOPIC_UPDATE, genesis_key, journal_knobs_key,
    parent_key, topic_create_key, topic_update_key,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentKind {
    Fork,
    Successor,
}

/// Where a fork or successor came from (SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parent {
    pub journal: Id,
    pub split: Vec<Id>,
    pub kind: ParentKind,
}

/// Who may start posts in a topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostRights {
    Members,
    Mods,
}

/// The facts of one journal entry. More types come in later steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalFacts {
    Genesis {
        admins: Vec<Id>,
        knobs: Knobs,
        parent: Option<Parent>,
    },
    Knobs(KnobChanges),
    TopicCreate {
        post_rights: PostRights,
    },
    TopicUpdate {
        topic: Id,
        post_rights: Option<PostRights>,
        archived: Option<bool>,
    },
    InviteCreate {
        invite_pub: PublicKey,
        uses: u16,
    },
    /// With an invite proof, or a join request without one.
    MemberAdmit {
        invite: Option<InviteProof>,
    },
    /// Approve a join request, a probation post, or a member.
    ModApprove {
        target: Id,
    },
    /// By the inviter (no reason needed) or a mod (reason required).
    InviteRevoke {
        invite: Id,
        reason: Option<ReasonCode>,
    },
    MemberRevoke {
        target: Id,
        reason: ReasonCode,
        sweep: Sweep,
        branch: bool,
    },
    MemberLeave {
        delete_content: bool,
        cut: Vec<LeaveCut>,
    },
}

impl ParentKind {
    pub fn name(&self) -> &'static str {
        match self {
            ParentKind::Fork => "fork",
            ParentKind::Successor => "successor",
        }
    }

    pub fn from_name(name: &str) -> Result<ParentKind, JournalError> {
        match name {
            "fork" => Ok(ParentKind::Fork),
            "successor" => Ok(ParentKind::Successor),
            _ => Err(JournalError::UnknownParentKind),
        }
    }
}

impl PostRights {
    pub fn name(&self) -> &'static str {
        match self {
            PostRights::Members => "members",
            PostRights::Mods => "mods",
        }
    }

    pub fn from_name(name: &str) -> Result<PostRights, JournalError> {
        match name {
            "members" => Ok(PostRights::Members),
            "mods" => Ok(PostRights::Mods),
            _ => Err(JournalError::UnknownPostRights),
        }
    }
}

impl JournalFacts {
    pub fn entry_type(&self) -> &'static str {
        match self {
            JournalFacts::Genesis { .. } => JOURNAL_GENESIS,
            JournalFacts::Knobs(_) => JOURNAL_KNOBS,
            JournalFacts::TopicCreate { .. } => TOPIC_CREATE,
            JournalFacts::TopicUpdate { .. } => TOPIC_UPDATE,
            JournalFacts::InviteCreate { .. } => INVITE_CREATE,
            JournalFacts::MemberAdmit { .. } => MEMBER_ADMIT,
            JournalFacts::ModApprove { .. } => MOD_APPROVE,
            JournalFacts::InviteRevoke { .. } => INVITE_REVOKE,
            JournalFacts::MemberRevoke { .. } => MEMBER_REVOKE,
            JournalFacts::MemberLeave { .. } => MEMBER_LEAVE,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            JournalFacts::Genesis {
                admins,
                knobs,
                parent,
            } => {
                let mut pairs = vec![
                    (Value::Uint(genesis_key::ADMINS), id_list(admins)),
                    (Value::Uint(genesis_key::KNOBS), knobs.to_value()),
                ];
                if let Some(parent) = parent {
                    pairs.push((Value::Uint(genesis_key::PARENT), parent_value(parent)));
                }
                Value::Map(pairs)
            }
            JournalFacts::Knobs(changes) => Value::Map(vec![(
                Value::Uint(journal_knobs_key::KNOBS),
                changes.to_value(),
            )]),
            JournalFacts::TopicCreate { post_rights } => Value::Map(vec![(
                Value::Uint(topic_create_key::POST_RIGHTS),
                text(post_rights.name()),
            )]),
            JournalFacts::TopicUpdate {
                topic,
                post_rights,
                archived,
            } => {
                let mut pairs = vec![(Value::Uint(topic_update_key::TOPIC), id_value(topic))];
                if let Some(rights) = post_rights {
                    pairs.push((
                        Value::Uint(topic_update_key::POST_RIGHTS),
                        text(rights.name()),
                    ));
                }
                if let Some(archived) = archived {
                    pairs.push((
                        Value::Uint(topic_update_key::ARCHIVED),
                        Value::Bool(*archived),
                    ));
                }
                Value::Map(pairs)
            }
            JournalFacts::InviteCreate { invite_pub, uses } => {
                invite_create_value(invite_pub, *uses)
            }
            JournalFacts::MemberAdmit { invite } => member_admit_value(invite),
            JournalFacts::ModApprove { target } => approve_value(target),
            JournalFacts::InviteRevoke { invite, reason } => invite_revoke_value(invite, reason),
            JournalFacts::MemberRevoke {
                target,
                reason,
                sweep,
                branch,
            } => member_revoke_value(target, *reason, *sweep, *branch),
            JournalFacts::MemberLeave {
                delete_content,
                cut,
            } => member_leave_value(*delete_content, cut),
        }
    }
}

/// Read a journal entry's facts and check every rule that needs only this entry.
/// Rules that need the rest of the journal come later.
pub fn read_journal_facts(envelope: &Envelope) -> Result<JournalFacts, JournalError> {
    if envelope.type_version != 1 {
        return Err(JournalError::UnknownTypeVersion);
    }
    let facts = &envelope.facts;
    let read = match envelope.entry_type.as_str() {
        JOURNAL_GENESIS => read_genesis(facts)?,
        JOURNAL_KNOBS => JournalFacts::Knobs(KnobChanges::from_value(field(
            facts,
            journal_knobs_key::KNOBS,
        )?)?),
        TOPIC_CREATE => JournalFacts::TopicCreate {
            post_rights: PostRights::from_name(get_text(facts, topic_create_key::POST_RIGHTS)?)?,
        },
        TOPIC_UPDATE => JournalFacts::TopicUpdate {
            topic: get_id(facts, topic_update_key::TOPIC)?,
            post_rights: match optional_text(facts, topic_update_key::POST_RIGHTS)? {
                Some(name) => Some(PostRights::from_name(name)?),
                None => None,
            },
            archived: optional_bool(facts, topic_update_key::ARCHIVED)?,
        },
        INVITE_CREATE => JournalFacts::InviteCreate {
            invite_pub: read_invite_pub(facts)?,
            uses: read_uses(facts)?,
        },
        MEMBER_ADMIT => JournalFacts::MemberAdmit {
            invite: read_invite_proof(facts)?,
        },
        MOD_APPROVE => JournalFacts::ModApprove {
            target: read_approve_target(facts)?,
        },
        INVITE_REVOKE => {
            let (invite, reason) = read_invite_revoke(facts)?;
            JournalFacts::InviteRevoke { invite, reason }
        }
        MEMBER_REVOKE => {
            let (target, reason, sweep, branch) = read_member_revoke(facts)?;
            JournalFacts::MemberRevoke {
                target,
                reason,
                sweep,
                branch,
            }
        }
        MEMBER_LEAVE => {
            let (delete_content, cut) = read_member_leave(facts)?;
            JournalFacts::MemberLeave {
                delete_content,
                cut,
            }
        }
        _ => return Err(JournalError::NotAJournalType),
    };
    check_body_presence(&read, envelope.body_hash.is_some())?;
    if let JournalFacts::Genesis { admins, .. } = &read {
        check_genesis(admins, envelope)?;
    }
    Ok(read)
}

fn read_genesis(facts: &Value) -> Result<JournalFacts, JournalError> {
    let admins = get_id_list(facts, genesis_key::ADMINS)?;
    let knobs = Knobs::from_value(field(facts, genesis_key::KNOBS)?)?;
    let parent = match facts.map_get(genesis_key::PARENT) {
        Some(value) => Some(read_parent(value)?),
        None => None,
    };
    Ok(JournalFacts::Genesis {
        admins,
        knobs,
        parent,
    })
}

fn read_parent(value: &Value) -> Result<Parent, JournalError> {
    if !matches!(value, Value::Map(_)) {
        return Err(EntryError::WrongType(genesis_key::PARENT).into());
    }
    let split = get_id_list(value, parent_key::SPLIT)?;
    if split.is_empty() || has_repeats(&split) {
        return Err(JournalError::BadSplit);
    }
    Ok(Parent {
        journal: get_id(value, parent_key::JOURNAL)?,
        split,
        kind: ParentKind::from_name(get_text(value, parent_key::KIND)?)?,
    })
}

/// Genesis and topic.create always have words. Knob and topic updates may
/// change only words, only facts, or both, but must change something.
fn check_body_presence(read: &JournalFacts, has_body: bool) -> Result<(), JournalError> {
    let changes_facts = match read {
        JournalFacts::Genesis { .. } | JournalFacts::TopicCreate { .. } => {
            return match has_body {
                true => Ok(()),
                false => Err(JournalError::BodyRequired),
            };
        }
        JournalFacts::InviteCreate { .. }
        | JournalFacts::MemberAdmit { .. }
        | JournalFacts::MemberLeave { .. } => {
            return match has_body {
                true => Err(JournalError::BodyNotAllowed),
                false => Ok(()),
            };
        }
        // A note is optional.
        JournalFacts::ModApprove { .. }
        | JournalFacts::InviteRevoke { .. }
        | JournalFacts::MemberRevoke { .. } => return Ok(()),
        JournalFacts::Knobs(changes) => !changes.is_empty(),
        JournalFacts::TopicUpdate {
            post_rights,
            archived,
            ..
        } => post_rights.is_some() || archived.is_some(),
    };
    if !changes_facts && !has_body {
        return Err(JournalError::NothingChanged);
    }
    Ok(())
}

/// Genesis is first, and its founder is one of a short list of admins (SPEC §13.3).
fn check_genesis(admins: &[Id], envelope: &Envelope) -> Result<(), JournalError> {
    if envelope.seq != 0 || !envelope.parents.is_empty() {
        return Err(JournalError::GenesisNotFirst);
    }
    if admins.is_empty() {
        return Err(JournalError::NoAdmins);
    }
    if admins.len() > MAX_ADMINS {
        return Err(JournalError::TooManyAdmins);
    }
    if has_repeats(admins) {
        return Err(JournalError::RepeatedAdmin);
    }
    match envelope.author {
        Some(founder) if admins.contains(&founder) => Ok(()),
        _ => Err(JournalError::FounderNotAdmin),
    }
}

fn has_repeats(ids: &[Id]) -> bool {
    ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
}

fn parent_value(parent: &Parent) -> Value {
    Value::Map(vec![
        (Value::Uint(parent_key::JOURNAL), id_value(&parent.journal)),
        (Value::Uint(parent_key::SPLIT), id_list(&parent.split)),
        (Value::Uint(parent_key::KIND), text(parent.kind.name())),
    ])
}

fn id_list(ids: &[Id]) -> Value {
    Value::Array(ids.iter().map(id_value).collect())
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
