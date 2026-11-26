//! Starting a journal's next volume (SPEC §7.2, §7.3): a successor whose
//! snapshot carries the members and recent posts. Archive the old one after.

use std::collections::BTreeMap;

use journal_core::journal::{
    Identities, JournalFacts, Parent, ParentKind, SnapshotPart, suggest_snapshot,
};
use journal_core::limits::MAX_SNAPSHOT_PARTS;
use journal_core::{Id, JournalError, SignedEnvelope};
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::home::Home;
use crate::info::volume_of;
use crate::journals::{folder_for, my_ids, save_local_files, sign_genesis};
use crate::me::MyIdentity;
use crate::sign::{Draft, sign_draft};
use crate::write::choose_parents;

const MONTH_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// Start `old`'s successor, named `name`, carrying posts active in the
/// last `months` months before `now`. Only an admin may; the admins come
/// along as they are. Returns the new journal's store.
pub fn start_successor(
    home: &Home,
    old: &JournalStore,
    me: &MyIdentity,
    identities: &Identities,
    name: &str,
    months: u16,
    now: u64,
) -> Result<JournalStore, DaemonError> {
    let state = old.state();
    let settings = state.current();
    if !settings.is_admin(&me.id) {
        return Err(DaemonError::Refused(JournalError::NotAdmin));
    }
    let view = old.view();
    let since = now.saturating_sub(u64::from(months) * MONTH_MS);
    let parts = suggest_snapshot(state, &view, old.placed(), since);
    if parts.len() > usize::from(MAX_SNAPSHOT_PARTS) {
        return Err(DaemonError::TooMuchToCarry);
    }
    let facts = JournalFacts::Genesis {
        admins: settings.admins.clone(),
        knobs: settings.knobs,
        parent: Some(Parent {
            journal: old.id(),
            split: choose_parents(state, old.placed(), None),
            kind: ParentKind::Successor,
        }),
    };
    let volume = volume_of(old)?.saturating_add(1);
    let (genesis, body) = sign_genesis(me, &facts, name, Some(volume))?;
    let signed_parts = sign_parts(me, &genesis, &parts)?;
    let folder = folder_for(home, &genesis.id);
    let owners = my_ids(home)?;
    let mut store = JournalStore::create_successor(
        &folder,
        &genesis,
        &body,
        &signed_parts,
        identities,
        &owners,
    )?;
    let (carried, bodies) = carried_from(old, &parts)?;
    store.add_batch(&carried, &bodies, identities)?;
    save_local_files(&folder, me, name)?;
    Ok(store)
}

/// Each part is the founder's next entry, after the one before it.
fn sign_parts(
    me: &MyIdentity,
    genesis: &SignedEnvelope,
    parts: &[SnapshotPart],
) -> Result<Vec<SignedEnvelope>, DaemonError> {
    let mut signed = Vec::new();
    let mut before = genesis.id;
    for (n, part) in parts.iter().enumerate() {
        let facts = JournalFacts::Snapshot(part.clone());
        let draft = Draft {
            log: Some(genesis.id),
            author: Some(me.id),
            entry_type: facts.entry_type().to_string(),
            facts: facts.to_value(),
            seq: n as u64 + 1,
            prev: Some(before),
            parents: vec![before],
            words: None,
            not_before: genesis.envelope.ts,
            time: None,
        };
        let entry = sign_draft(draft, &me.device)?.entry;
        before = entry.id;
        signed.push(entry);
    }
    Ok(signed)
}

/// The carried entries, in snapshot order, and their words.
fn carried_from(
    old: &JournalStore,
    parts: &[SnapshotPart],
) -> Result<(Vec<SignedEnvelope>, Vec<Vec<u8>>), DaemonError> {
    let placed: BTreeMap<Id, &SignedEnvelope> = old.placed().iter().map(|e| (e.id, e)).collect();
    let mut entries = Vec::new();
    let mut bodies = Vec::new();
    for id in parts.iter().flat_map(|p| p.carried.iter()) {
        let Some(entry) = placed.get(id) else {
            continue;
        };
        if let Some(hash) = entry.envelope.body_hash
            && let Some(bytes) = old.body(&hash)?
        {
            bodies.push(bytes);
        }
        entries.push((*entry).clone());
    }
    Ok((entries, bodies))
}
