//! Adding and removing admins, with approvals passed between admins by
//! copy and paste (SPEC §6.9). With one admin, the one admin just acts.

use journal_core::Id;
use journal_core::display::{Sigil, sigil};
use journal_core::journal::Approval;
use journal_daemon::hex::id_to_hex;
use journal_daemon::proposals::{self, MAX_OPEN, Pending, PendingProposal};
use journal_daemon::quorum::{
    AdminChange, Proposal, approvals_needed, approve, finish, read_approval,
};
use journal_daemon::read::{self, MemberItem, name_of};
use journal_daemon::write::writer_for;
use journal_daemon::{DaemonError, json};
use serde::Serialize;
use tauri::State;

use crate::commands::parse_id;
use crate::state::{AppState, Opened};
use crate::writes::parse_reason;

type Reply<T> = Result<T, String>;

fn text(error: DaemonError) -> String {
    error.to_string()
}

/// What a proposal does, for the page to put in words.
#[derive(Serialize)]
pub struct ProposalOut {
    pub block: String,
    /// "add_admin" or "remove_admin".
    pub kind: &'static str,
    #[serde(serialize_with = "json::id")]
    pub target: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
    pub reason: Option<&'static str>,
    /// Approvals pasted in so far.
    pub approvals: usize,
}

#[derive(Serialize)]
pub struct AdminsOut {
    pub admins: Vec<MemberItem>,
    /// Other admins who must approve a change.
    pub needed: usize,
    pub proposals: Vec<ProposalOut>,
}

fn describe(proposal: &Proposal, block: String, approvals: usize) -> ProposalOut {
    let (kind, reason) = match proposal.change {
        AdminChange::Add(_) => ("add_admin", None),
        AdminChange::Remove { reason, .. } => ("remove_admin", Some(reason.name())),
    };
    let target = proposal.target();
    ProposalOut {
        block,
        kind,
        target,
        name: name_of(&target),
        sigil: sigil(&target),
        reason,
        approvals,
    }
}

#[tauri::command]
pub async fn admins(state: State<'_, AppState>) -> Reply<AdminsOut> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let local = opened.local()?;
    let pending = proposals::load(&opened.folder).map_err(text)?;
    let proposals = pending
        .proposals
        .into_iter()
        .filter_map(|p| {
            let proposal = Proposal::from_block(&p.block).ok()?;
            Some(describe(&proposal, p.block, p.approvals.len()))
        })
        .collect();
    Ok(AdminsOut {
        admins: read::members(&local.store)
            .into_iter()
            .filter(|m| m.role == Some("admin"))
            .collect(),
        needed: approvals_needed(&local.store),
        proposals,
    })
}

/// Make or remove an admin. Done at once when no approvals are needed;
/// otherwise kept as a proposal. Returns true when done.
#[tauri::command]
pub async fn propose_admin(
    state: State<'_, AppState>,
    target: String,
    add: bool,
    reason: Option<String>,
) -> Reply<bool> {
    let target = parse_id(&target)?;
    let change = match add {
        true => AdminChange::Add(target),
        false => AdminChange::Remove {
            target,
            reason: parse_reason(reason.as_deref().unwrap_or(""))?,
        },
    };
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mut local = opened.local()?;
    let proposal = Proposal::new(local.store.id(), change).map_err(text)?;
    if approvals_needed(&local.store) == 0 {
        let mut writer = writer_for(&mut local).map_err(text)?;
        finish(&mut writer, &proposal, Vec::new()).map_err(text)?;
        return Ok(true);
    }
    let mut pending = proposals::load(&opened.folder).map_err(text)?;
    if pending.proposals.len() >= MAX_OPEN {
        return Err("too many open proposals; finish or cancel some first".to_string());
    }
    pending.proposals.push(PendingProposal {
        block: proposal.to_block().map_err(text)?,
        approvals: Vec::new(),
    });
    proposals::save(&opened.folder, &pending).map_err(text)?;
    Ok(false)
}

/// Add an approval another admin sent back for one of your proposals.
#[tauri::command]
pub async fn add_approval(
    state: State<'_, AppState>,
    block: String,
    approval: String,
) -> Reply<()> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mut pending = proposals::load(&opened.folder).map_err(text)?;
    let found = find(&mut pending, &block)?;
    let proposal = Proposal::from_block(&found.block).map_err(text)?;
    let new = read_approval(&proposal, &approval).map_err(text)?;
    for old in &found.approvals {
        if read_approval(&proposal, old).is_ok_and(|a| a.admin == new.admin) {
            return Err("that admin's approval is already in".to_string());
        }
    }
    found.approvals.push(approval.split_whitespace().collect());
    proposals::save(&opened.folder, &pending).map_err(text)
}

/// Sign the change with the approvals you have. Core checks there are enough.
#[tauri::command]
pub async fn finish_proposal(state: State<'_, AppState>, block: String) -> Reply<()> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    let mut pending = proposals::load(&opened.folder).map_err(text)?;
    let found = find(&mut pending, &block)?.clone();
    let proposal = Proposal::from_block(&found.block).map_err(text)?;
    let approvals: Vec<Approval> = found
        .approvals
        .iter()
        .filter_map(|a| read_approval(&proposal, a).ok())
        .collect();
    {
        let mut local = opened.local()?;
        let mut writer = writer_for(&mut local).map_err(text)?;
        finish(&mut writer, &proposal, approvals).map_err(text)?;
    }
    drop_proposal(opened, &block)
}

#[tauri::command]
pub async fn cancel_proposal(state: State<'_, AppState>, block: String) -> Reply<()> {
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    drop_proposal(opened, &block)
}

/// What a pasted proposal does, before you approve it.
#[tauri::command]
pub async fn read_proposal(state: State<'_, AppState>, block: String) -> Reply<ProposalOut> {
    let proposal = Proposal::from_block(&block).map_err(text)?;
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    if proposal.journal != opened.id {
        return Err(format!(
            "this proposal is for another journal ({}…); open that one first",
            &id_to_hex(&proposal.journal)[..12]
        ));
    }
    Ok(describe(&proposal, block, 0))
}

/// Approve another admin's proposal. Returns the block to send back.
#[tauri::command]
pub async fn approve_proposal(state: State<'_, AppState>, block: String) -> Reply<String> {
    let proposal = Proposal::from_block(&block).map_err(text)?;
    let slot = state.slot();
    let opened = slot.as_ref().ok_or("no journal is open")?;
    if proposal.journal != opened.id {
        return Err("this proposal is for another journal".to_string());
    }
    let local = opened.local()?;
    let me = local.me.as_ref().ok_or("you have no identity here")?;
    if !local.store.state().current().is_admin(&me.identity) {
        return Err("only admins can approve this".to_string());
    }
    approve(&proposal, me.identity, &me.device).map_err(text)
}

fn find<'a>(pending: &'a mut Pending, block: &str) -> Reply<&'a mut PendingProposal> {
    let wanted: String = block.split_whitespace().collect();
    pending
        .proposals
        .iter_mut()
        .find(|p| p.block == wanted)
        .ok_or_else(|| "that proposal isn't open any more".to_string())
}

fn drop_proposal(opened: &Opened, block: &str) -> Reply<()> {
    let wanted: String = block.split_whitespace().collect();
    let mut pending = proposals::load(&opened.folder).map_err(text)?;
    pending.proposals.retain(|p| p.block != wanted);
    proposals::save(&opened.folder, &pending).map_err(text)
}
