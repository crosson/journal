//! Reading and checking the facts of every journal entry type (SPEC §13.3).

use crate::cbor::Value;
use crate::envelope::Envelope;
use crate::error::JournalError;
use crate::fields::{field, get_id, get_id_list, get_text, id_value, optional_bool, optional_text};
use crate::id::Id;
use crate::journal::content_facts::{
    one_id_value, read_comment_post, read_delete_target, read_edit_target, read_post_topic,
    read_star, star_value,
};
use crate::journal::genesis::{
    Parent, PostRights, check_genesis, id_list, parent_value, read_parent,
};
use crate::journal::knobs::{KnobChanges, Knobs};
use crate::journal::member_facts::{
    InviteProof, LeaveCut, approve_value, invite_create_value, invite_revoke_value,
    member_admit_value, member_leave_value, member_revoke_value, read_approve_target,
    read_invite_proof, read_invite_pub, read_invite_revoke, read_member_leave, read_member_revoke,
    read_uses,
};
use crate::journal::mod_facts::{
    lock_value, move_value, pin_value, read_lock, read_move, read_pin,
};
use crate::journal::reason::{ReasonCode, Sweep};
use crate::keys::PublicKey;
use crate::registry::{
    COMMENT_CREATE, CONTENT_DELETE, CONTENT_EDIT, INVITE_CREATE, INVITE_REVOKE, JOURNAL_GENESIS,
    JOURNAL_KNOBS, MEMBER_ADMIT, MEMBER_LEAVE, MEMBER_REVOKE, MOD_APPROVE, MOD_LOCK, MOD_MOVE,
    MOD_PIN, POST_CREATE, STAR_SET, TOPIC_CREATE, TOPIC_UPDATE, comment_create_key,
    content_delete_key, content_edit_key, genesis_key, journal_knobs_key, post_create_key,
    topic_create_key, topic_update_key,
};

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
    PostCreate {
        topic: Id,
    },
    CommentCreate {
        post: Id,
    },
    /// Always targets the original post or comment.
    ContentEdit {
        target: Id,
    },
    StarSet {
        post: Id,
        on: bool,
    },
    ContentDelete {
        target: Id,
    },
    /// `position: None` unpins.
    ModPin {
        post: Id,
        position: Option<u16>,
        reason: Option<ReasonCode>,
    },
    ModLock {
        post: Id,
        locked: bool,
        reason: Option<ReasonCode>,
    },
    ModMove {
        post: Id,
        to_topic: Id,
        reason: ReasonCode,
    },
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
            JournalFacts::PostCreate { .. } => POST_CREATE,
            JournalFacts::CommentCreate { .. } => COMMENT_CREATE,
            JournalFacts::ContentEdit { .. } => CONTENT_EDIT,
            JournalFacts::StarSet { .. } => STAR_SET,
            JournalFacts::ContentDelete { .. } => CONTENT_DELETE,
            JournalFacts::ModPin { .. } => MOD_PIN,
            JournalFacts::ModLock { .. } => MOD_LOCK,
            JournalFacts::ModMove { .. } => MOD_MOVE,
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
            JournalFacts::PostCreate { topic } => one_id_value(post_create_key::TOPIC, topic),
            JournalFacts::CommentCreate { post } => one_id_value(comment_create_key::POST, post),
            JournalFacts::ContentEdit { target } => one_id_value(content_edit_key::TARGET, target),
            JournalFacts::StarSet { post, on } => star_value(post, *on),
            JournalFacts::ContentDelete { target } => {
                one_id_value(content_delete_key::TARGET, target)
            }
            JournalFacts::ModPin {
                post,
                position,
                reason,
            } => pin_value(post, *position, reason),
            JournalFacts::ModLock {
                post,
                locked,
                reason,
            } => lock_value(post, *locked, reason),
            JournalFacts::ModMove {
                post,
                to_topic,
                reason,
            } => move_value(post, to_topic, *reason),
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
        POST_CREATE => JournalFacts::PostCreate {
            topic: read_post_topic(facts)?,
        },
        COMMENT_CREATE => JournalFacts::CommentCreate {
            post: read_comment_post(facts)?,
        },
        CONTENT_EDIT => JournalFacts::ContentEdit {
            target: read_edit_target(facts)?,
        },
        STAR_SET => {
            let (post, on) = read_star(facts)?;
            JournalFacts::StarSet { post, on }
        }
        CONTENT_DELETE => JournalFacts::ContentDelete {
            target: read_delete_target(facts)?,
        },
        MOD_PIN => {
            let (post, position, reason) = read_pin(facts)?;
            JournalFacts::ModPin {
                post,
                position,
                reason,
            }
        }
        MOD_LOCK => {
            let (post, locked, reason) = read_lock(facts)?;
            JournalFacts::ModLock {
                post,
                locked,
                reason,
            }
        }
        MOD_MOVE => {
            let (post, to_topic, reason) = read_move(facts)?;
            JournalFacts::ModMove {
                post,
                to_topic,
                reason,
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

/// Genesis, topics, posts, comments, and edits always have words. Knob and
/// topic updates may change only words, only facts, or both, but must change something.
fn check_body_presence(read: &JournalFacts, has_body: bool) -> Result<(), JournalError> {
    let changes_facts = match read {
        JournalFacts::Genesis { .. }
        | JournalFacts::TopicCreate { .. }
        | JournalFacts::PostCreate { .. }
        | JournalFacts::CommentCreate { .. }
        | JournalFacts::ContentEdit { .. } => {
            return match has_body {
                true => Ok(()),
                false => Err(JournalError::BodyRequired),
            };
        }
        JournalFacts::InviteCreate { .. }
        | JournalFacts::MemberAdmit { .. }
        | JournalFacts::MemberLeave { .. }
        | JournalFacts::StarSet { .. }
        | JournalFacts::ContentDelete { .. } => {
            return match has_body {
                true => Err(JournalError::BodyNotAllowed),
                false => Ok(()),
            };
        }
        // A note is optional.
        JournalFacts::ModApprove { .. }
        | JournalFacts::InviteRevoke { .. }
        | JournalFacts::MemberRevoke { .. }
        | JournalFacts::ModPin { .. }
        | JournalFacts::ModLock { .. }
        | JournalFacts::ModMove { .. } => return Ok(()),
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

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
