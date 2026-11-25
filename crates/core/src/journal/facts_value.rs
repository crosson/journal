//! Turning journal facts back into a CBOR map, for signing and tests.

use crate::cbor::Value;
use crate::fields::id_value;
use crate::journal::archive::archive_value;
use crate::journal::content_facts::{one_id_value, star_value};
use crate::journal::facts::JournalFacts;
use crate::journal::genesis::{id_list, parent_value};
use crate::journal::member_facts::{
    approve_value, invite_create_value, invite_revoke_value, member_admit_value,
    member_leave_value, member_revoke_value,
};
use crate::journal::mod_facts::{hide_value, lock_value, move_value, pin_value, prune_value};
use crate::journal::proposals::{
    approve_value as quorum_approve_value, cancel_value, propose_value,
};
use crate::journal::role_facts::{role_grant_value, role_revoke_value};
use crate::journal::snapshot::snapshot_value;
use crate::registry::{
    comment_create_key, content_delete_key, content_edit_key, genesis_key, journal_knobs_key,
    post_create_key, topic_create_key, topic_update_key,
};

impl JournalFacts {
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
            JournalFacts::ModHide {
                target,
                hidden,
                reason,
            } => hide_value(target, *hidden, reason),
            JournalFacts::ModPrune { target, reason } => prune_value(target, *reason),
            JournalFacts::RoleGrant {
                target,
                role,
                quorum,
            } => role_grant_value(target, *role, quorum),
            JournalFacts::RoleRevoke {
                target,
                role,
                reason,
                quorum,
            } => role_revoke_value(target, *role, reason, quorum),
            JournalFacts::Archive {
                successor,
                snapshot,
                final_heads,
                quorum,
            } => archive_value(successor, snapshot, final_heads, quorum),
            JournalFacts::Snapshot(part) => snapshot_value(part),
            JournalFacts::QuorumPropose {
                action,
                facts,
                approval,
            } => propose_value(action, facts, approval),
            JournalFacts::QuorumApprove { proposal, approval } => {
                quorum_approve_value(proposal, approval)
            }
            JournalFacts::QuorumCancel { proposal } => cancel_value(proposal),
        }
    }
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}
