//! May this device sign this journal entry? (SPEC §4.4, §9.2 step 2)

use std::collections::BTreeMap;

use crate::error::{IdentityError, JournalError};
use crate::id::Id;
use crate::identity::{Action, IdentityState, Permission, check_device};
use crate::journal::facts::JournalFacts;
use crate::journal::state::JournalState;
use crate::signed::SignedEnvelope;

/// Identity states we have, by identity ID.
pub type Identities = BTreeMap<Id, IdentityState>;

/// What we can say about an entry's signer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerVerdict {
    Allowed,
    /// The author's identity log hasn't arrived: no verdict yet.
    Wait,
    Refused(JournalError),
}

/// Every action but `sync`, for entries that any action may sign.
const ANY_ACTION: [Action; 7] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
    Action::Moderate,
];

/// Check the signer holds a cert from the author allowing what this entry
/// does. Revocation and retire cuts are applied later (see `cuts.rs`).
pub fn check_signer(
    state: &JournalState,
    identities: &Identities,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
) -> SignerVerdict {
    match signer_permission(state, identities, entry, facts) {
        Ok(_) => SignerVerdict::Allowed,
        Err(verdict) => verdict,
    }
}

/// The permission that lets this signer make this entry, with any revoke or
/// retire cut that limits it.
pub fn signer_permission(
    state: &JournalState,
    identities: &Identities,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
) -> Result<Permission, SignerVerdict> {
    let Some(author) = entry.envelope.author else {
        return Err(SignerVerdict::Refused(JournalError::Device(
            IdentityError::WrongAuthor,
        )));
    };
    let Some(identity) = identities.get(&author) else {
        return Err(SignerVerdict::Wait);
    };
    let signer = &entry.envelope.signer;
    let ts = entry.envelope.ts;
    let actions = match action_for(state, facts, &author) {
        Some(action) => vec![action],
        None => ANY_ACTION.to_vec(),
    };
    let mut refusal = IdentityError::ActionNotGranted;
    for action in actions {
        match check_device(identity, signer, &state.id, action, ts) {
            Ok(permission) => return Ok(permission),
            Err(error) => refusal = error,
        }
    }
    Err(SignerVerdict::Refused(JournalError::Device(refusal)))
}

/// The action an entry needs (SPEC §4.4 table). None means any one action
/// will do: leaving and stepping down only give power away.
fn action_for(state: &JournalState, facts: &JournalFacts, author: &Id) -> Option<Action> {
    match facts {
        JournalFacts::PostCreate { .. } | JournalFacts::MemberAdmit { .. } => Some(Action::Post),
        JournalFacts::CommentCreate { .. } => Some(Action::Comment),
        JournalFacts::StarSet { .. } => Some(Action::Star),
        JournalFacts::ContentEdit { .. } => Some(Action::Edit),
        JournalFacts::ContentDelete { .. } => Some(Action::Delete),
        JournalFacts::InviteCreate { .. } => Some(Action::Invite),
        JournalFacts::InviteRevoke { invite, .. } => {
            let own = state
                .accepted
                .get(invite)
                .is_some_and(|e| e.author == *author);
            Some(if own {
                Action::Invite
            } else {
                Action::Moderate
            })
        }
        JournalFacts::MemberLeave { .. } => None,
        JournalFacts::RoleRevoke { target, .. } if target == author => None,
        JournalFacts::Genesis { .. }
        | JournalFacts::Knobs(_)
        | JournalFacts::TopicCreate { .. }
        | JournalFacts::TopicUpdate { .. }
        | JournalFacts::RoleGrant { .. }
        | JournalFacts::RoleRevoke { .. }
        | JournalFacts::Archive { .. }
        | JournalFacts::Snapshot(_)
        | JournalFacts::ModApprove { .. }
        | JournalFacts::ModPin { .. }
        | JournalFacts::ModLock { .. }
        | JournalFacts::ModMove { .. }
        | JournalFacts::ModHide { .. }
        | JournalFacts::ModPrune { .. }
        | JournalFacts::MemberRevoke { .. }
        | JournalFacts::QuorumPropose { .. }
        | JournalFacts::QuorumApprove { .. }
        | JournalFacts::QuorumCancel { .. } => Some(Action::Moderate),
    }
}
