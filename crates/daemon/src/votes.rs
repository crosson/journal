//! Admin proposals inside the journal (SPEC §6.9). An admin proposes; the
//! others approve in the app; whoever's yes makes the majority publishes
//! the action with every carried approval in it.

use journal_core::Id;
use journal_core::journal::{
    Approval, JournalFacts, OwnApproval, Quorum, is_cancelled, proposal_digest, proposed_facts,
    quorum_digest,
};
use journal_core::registry::QUORUM_PROPOSE;
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

/// A proposal still waiting: not cancelled, and its action not done yet.
#[derive(Debug, Clone)]
pub struct OpenProposal {
    pub id: Id,
    pub proposer: Id,
    /// When the proposer's clock said it was made.
    pub time: u64,
    /// The action, with no approvals.
    pub action: JournalFacts,
    /// Admins who agree so far, the proposer first. Only current admins.
    pub agreed: Vec<Id>,
    /// How many must agree: more than half of the admins.
    pub majority: usize,
}

/// What a click on Approve did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approved {
    /// Your yes was added; more are needed.
    Added(Id),
    /// Your yes made the majority, so the action itself was published.
    Done(Id),
}

pub fn open_proposals(store: &JournalStore) -> Vec<OpenProposal> {
    let state = store.state();
    let all = state.everything();
    let settings = state.current();
    let majority = settings.admins.len() / 2 + 1;
    let done: Vec<Id> = state.quorum_digests.values().copied().collect();
    let mut found = Vec::new();
    for id in state.by_type.get(QUORUM_PROPOSE).into_iter().flatten() {
        let Some(accepted) = state.accepted.get(id) else {
            continue;
        };
        let Some((name, digest)) = proposal_digest(&accepted.facts) else {
            continue;
        };
        if done.contains(&digest) || is_cancelled(state, &all, &digest) {
            continue;
        }
        let JournalFacts::QuorumPropose { facts, .. } = &accepted.facts else {
            continue;
        };
        let Ok(action) = proposed_facts(&name, facts) else {
            continue;
        };
        let agreed = carried(store, id)
            .iter()
            .map(|a| a.admin)
            .filter(|admin| settings.is_admin(admin))
            .collect();
        found.push(OpenProposal {
            id: *id,
            proposer: accepted.author,
            time: time_of(store, id),
            action,
            agreed,
            majority,
        });
    }
    found.sort_by_key(|p| (p.time, p.id));
    found
}

/// Propose a quorum action, approving it yourself. `action` has its nonce
/// and no approvals.
pub fn propose(writer: &mut Writer<'_>, action: &JournalFacts) -> Result<Id, DaemonError> {
    let entry_type = action.entry_type();
    let facts = action.to_value();
    let approval = own_approval(writer, entry_type, &facts)?;
    let propose = JournalFacts::QuorumPropose {
        action: entry_type.to_string(),
        facts,
        approval,
    };
    write_as(writer, &propose, None)
}

/// Say yes. If yours makes the majority, publish the action instead: one
/// click both approves and does it (SPEC §6.9).
pub fn approve(writer: &mut Writer<'_>, proposal: &Id) -> Result<Approved, DaemonError> {
    let open = find_open(writer.store, proposal)?;
    let me = writer.author;
    let mut agreed = open.agreed.clone();
    if !agreed.contains(&me) {
        agreed.push(me);
    }
    if agreed.len() >= open.majority {
        return Ok(Approved::Done(publish(writer, proposal)?));
    }
    let entry_type = open.action.entry_type();
    let approval = own_approval(writer, entry_type, &open.action.to_value())?;
    let facts = JournalFacts::QuorumApprove {
        proposal: *proposal,
        approval,
    };
    Ok(Approved::Added(write_as(writer, &facts, None)?))
}

/// Withdraw your own proposal.
pub fn cancel(writer: &mut Writer<'_>, proposal: &Id) -> Result<Id, DaemonError> {
    write_as(
        writer,
        &JournalFacts::QuorumCancel {
            proposal: *proposal,
        },
        None,
    )
}

/// Publish the action with every carried approval but your own: as its
/// author, you count already. Core checks there are enough.
pub fn publish(writer: &mut Writer<'_>, proposal: &Id) -> Result<Id, DaemonError> {
    let open = find_open(writer.store, proposal)?;
    let me = writer.author;
    let approvals: Vec<Approval> = carried(writer.store, proposal)
        .into_iter()
        .filter(|a| a.admin != me)
        .collect();
    write_as(writer, &with_approvals(open.action, approvals), None)
}

fn find_open(store: &JournalStore, proposal: &Id) -> Result<OpenProposal, DaemonError> {
    open_proposals(store)
        .into_iter()
        .find(|p| p.id == *proposal)
        .ok_or(DaemonError::NotThisProposal)
}

/// The proposer's approval and every approve's, one per admin.
fn carried(store: &JournalStore, proposal: &Id) -> Vec<Approval> {
    let state = store.state();
    let all = state.everything();
    let mut found: Vec<Approval> = Vec::new();
    let mut add = |admin: Id, own: &OwnApproval| {
        if !found.iter().any(|a| a.admin == admin) {
            found.push(Approval {
                admin,
                signer: own.signer,
                sig: own.sig,
            });
        }
    };
    if let Some(accepted) = state.accepted.get(proposal)
        && let JournalFacts::QuorumPropose { approval, .. } = &accepted.facts
    {
        add(accepted.author, approval);
    }
    for (_, accepted) in state.pointing_in(*proposal, &all) {
        if let JournalFacts::QuorumApprove { approval, .. } = &accepted.facts {
            add(accepted.author, approval);
        }
    }
    found
}

/// Your approval of this action, signed by the device you write with.
fn own_approval(
    writer: &Writer<'_>,
    entry_type: &str,
    facts: &journal_core::cbor::Value,
) -> Result<OwnApproval, DaemonError> {
    let digest = quorum_digest(entry_type, facts).ok_or(DaemonError::BadBlock)?;
    Ok(OwnApproval {
        signer: writer.device.public_key(),
        sig: writer
            .device
            .sign_approval(&writer.store.id(), entry_type, &digest),
    })
}

fn with_approvals(action: JournalFacts, approvals: Vec<Approval>) -> JournalFacts {
    let fill = |quorum: Quorum| Quorum {
        nonce: quorum.nonce,
        approvals: approvals.clone(),
    };
    match action {
        JournalFacts::RoleGrant {
            target,
            role,
            quorum,
        } => JournalFacts::RoleGrant {
            target,
            role,
            quorum: quorum.map(fill),
        },
        JournalFacts::RoleRevoke {
            target,
            role,
            reason,
            quorum,
        } => JournalFacts::RoleRevoke {
            target,
            role,
            reason,
            quorum: quorum.map(fill),
        },
        JournalFacts::Archive {
            successor,
            snapshot,
            final_heads,
            quorum,
        } => JournalFacts::Archive {
            successor,
            snapshot,
            final_heads,
            quorum: fill(quorum),
        },
        other => other,
    }
}

fn time_of(store: &JournalStore, id: &Id) -> u64 {
    store
        .placed()
        .iter()
        .find(|e| e.id == *id)
        .map_or(0, |e| e.envelope.ts)
}
