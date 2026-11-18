//! Reading a journal's entries in any arrival order (SPEC §9).

use std::collections::{BTreeMap, BTreeSet};

use crate::error::JournalError;
use crate::id::Id;
use crate::journal::bodies::{
    Bodies, BodyFault, bad_body_proofs, body_verdict, record_failures, uncovered_failures,
};
use crate::journal::chain::{check_chain, find_forks, forked_entries};
use crate::journal::content_rules::{
    check_comment, check_delete, check_edit, check_post, check_star,
};
use crate::journal::device::{Identities, SignerVerdict, check_signer};
use crate::journal::facts::{JournalFacts, read_journal_facts};
use crate::journal::hide_prune::{check_hide, check_prune};
use crate::journal::knobs::{Admission, KnobChanges, Visibility};
use crate::journal::member_rules::{
    admit_info, check_admit, check_approve, check_invite_create, check_invite_revoke, check_leave,
    check_member_revoke, revoked_people,
};
use crate::journal::mod_rules::{check_move, check_post_action};
use crate::journal::quorum::{check_quorum, quorum_digest};
use crate::journal::roles::{check_role_grant, check_role_revoke};
use crate::journal::settings::Settings;
use crate::journal::state::{Accepted, JournalState};
use crate::signed::SignedEnvelope;

/// Read one journal. `entries` may be in any order and may include duplicates;
/// `bodies` and `identities` hold whatever bodies and identity logs we have.
/// The answer is always the same.
pub fn build_journal(
    journal: &Id,
    entries: &[SignedEnvelope],
    bodies: &Bodies,
    identities: &Identities,
) -> Result<JournalState, JournalError> {
    let mut list: Vec<&SignedEnvelope> = entries.iter().collect();
    list.sort_by_key(|entry| entry.id);
    list.dedup_by_key(|entry| entry.id);
    let by_id: BTreeMap<Id, &SignedEnvelope> = list.iter().map(|e| (e.id, *e)).collect();
    check_genesis(journal, &list, bodies, identities)?;
    let forks = find_forks(journal, &list);
    let voided = forked_entries(journal, &forks);

    // Judge envelopes, drop entries whose body fails and isn't covered, and
    // judge again: dropping one can uncover another. Stops when nothing changes.
    let mut failed: BTreeMap<Id, BodyFault> = BTreeMap::new();
    loop {
        let skip: BTreeSet<Id> = failed.keys().copied().collect();
        let mut state = judge_envelopes(journal, &list, &skip, &voided, identities)?;
        let new = uncovered_failures(&state, &by_id, bodies);
        if new.is_empty() {
            record_failures(&mut state, &failed);
            let facts = readable_facts(&list);
            state.bad_bodies = bad_body_proofs(&state, &by_id, &facts, bodies);
            state.forks = forks;
            return Ok(state);
        }
        failed.extend(new);
    }
}

/// Nothing in a journal can be judged until its genesis checks out: the
/// founder's device may found it, and its body passes.
fn check_genesis(
    journal: &Id,
    list: &[&SignedEnvelope],
    bodies: &Bodies,
    identities: &Identities,
) -> Result<(), JournalError> {
    let state = start_from_genesis(journal, list)?;
    let Some(genesis) = list.iter().find(|entry| entry.id == *journal) else {
        return Err(JournalError::NoGenesis);
    };
    let facts = read_journal_facts(&genesis.envelope)?;
    match check_signer(&state, identities, genesis, &facts) {
        SignerVerdict::Allowed => {}
        SignerVerdict::Wait => return Err(JournalError::FounderIdentityMissing),
        SignerVerdict::Refused(error) => return Err(error),
    }
    match body_verdict(&state, genesis, &facts, bodies) {
        Ok(()) => Ok(()),
        Err(BodyFault::Missing) => Err(JournalError::GenesisBodyMissing),
        Err(BodyFault::Bad(_)) => Err(JournalError::BadBody),
    }
}

fn readable_facts(list: &[&SignedEnvelope]) -> BTreeMap<Id, JournalFacts> {
    list.iter()
        .filter_map(|e| read_journal_facts(&e.envelope).ok().map(|f| (e.id, f)))
        .collect()
}

/// Judge every envelope except those in `skip`, as if each body were fine.
fn judge_envelopes(
    journal: &Id,
    list: &[&SignedEnvelope],
    skip: &BTreeSet<Id>,
    voided: &BTreeSet<Id>,
    identities: &Identities,
) -> Result<JournalState, JournalError> {
    let mut state = start_from_genesis(journal, list)?;
    let mut waiting = Vec::new();
    for entry in list.iter().copied() {
        if entry.id == *journal || skip.contains(&entry.id) {
            continue;
        }
        match read_for_journal(journal, entry) {
            Ok(facts) => waiting.push((entry, facts)),
            Err(JournalError::NeedsNewerProtocol) => {
                state.needs_newer = true;
                state.not_placed.push(entry.id);
            }
            Err(error) => state.rejected.push((entry.id, error)),
        }
    }
    judge_in_causal_order(&mut state, waiting, voided, identities);
    state.rejected.sort_by_key(|(id, _)| *id);
    state.not_placed.sort();
    Ok(state)
}

fn start_from_genesis(
    journal: &Id,
    entries: &[&SignedEnvelope],
) -> Result<JournalState, JournalError> {
    let Some(genesis) = entries.iter().find(|entry| entry.id == *journal) else {
        return Err(JournalError::NoGenesis);
    };
    let facts = read_journal_facts(&genesis.envelope)?;
    let JournalFacts::Genesis { admins, knobs, .. } = &facts else {
        return Err(JournalError::NoGenesis);
    };
    let founder = genesis.envelope.author.ok_or(JournalError::NoGenesis)?;
    let mut accepted = BTreeMap::new();
    let genesis_admins = admins.clone();
    let genesis_knobs = *knobs;
    accepted.insert(
        *journal,
        Accepted {
            author: founder,
            facts,
            past: BTreeSet::new(),
        },
    );
    Ok(JournalState {
        id: *journal,
        founder,
        genesis_admins,
        genesis_knobs,
        accepted,
        admits: BTreeMap::new(),
        removals: BTreeMap::new(),
        quorum_digests: BTreeMap::new(),
        posts_without_approval: BTreeSet::new(),
        held_when_made: BTreeSet::new(),
        rejected: Vec::new(),
        not_placed: Vec::new(),
        bad_bodies: Vec::new(),
        links: BTreeMap::new(),
        signed: BTreeMap::from([(*journal, (genesis.envelope.signer, genesis.envelope.seq))]),
        forks: Vec::new(),
        needs_newer: false,
    })
}

/// Checks that need only the entry and the journal ID.
fn read_for_journal(journal: &Id, entry: &SignedEnvelope) -> Result<JournalFacts, JournalError> {
    if entry.envelope.log != Some(*journal) {
        return Err(JournalError::WrongLog);
    }
    if entry.envelope.parents.is_empty() {
        return Err(JournalError::NoParents);
    }
    read_journal_facts(&entry.envelope)
}

/// Judge each entry once all its parents are accepted. A verdict depends only
/// on the entry and its own causal past, so the order we go in doesn't matter.
fn judge_in_causal_order(
    state: &mut JournalState,
    mut waiting: Vec<(&SignedEnvelope, JournalFacts)>,
    voided: &BTreeSet<Id>,
    identities: &Identities,
) {
    loop {
        let mut progress = false;
        let mut still_waiting = Vec::new();
        for (entry, facts) in waiting {
            let Some(past) = state.past_of(&entry.envelope.parents) else {
                still_waiting.push((entry, facts));
                continue;
            };
            if voided.contains(&entry.id) {
                progress = true;
                state.links.insert(entry.id, past);
                continue;
            }
            match check_signer(state, identities, entry, &facts) {
                SignerVerdict::Allowed => {}
                SignerVerdict::Wait => {
                    still_waiting.push((entry, facts));
                    continue;
                }
                SignerVerdict::Refused(error) => {
                    progress = true;
                    state.rejected.push((entry.id, error));
                    continue;
                }
            }
            match check_chain(state, entry, &past) {
                Ok(()) => {}
                Err(JournalError::PrevVoid) => {
                    still_waiting.push((entry, facts));
                    continue;
                }
                Err(error) => {
                    progress = true;
                    state.rejected.push((entry.id, error));
                    continue;
                }
            }
            let settings = state.settings_at(&past);
            // Only a verdict counts as progress; waiting again does not.
            match check_entry(state, &settings, &past, entry, &facts, identities) {
                Ok(()) => {
                    progress = true;
                    accept(state, &settings, entry, facts, past);
                }
                Err(JournalError::ApproverIdentityMissing) => {
                    still_waiting.push((entry, facts));
                }
                Err(error) => {
                    progress = true;
                    state.rejected.push((entry.id, error));
                }
            }
        }
        waiting = still_waiting;
        if !progress {
            break;
        }
    }
    state
        .not_placed
        .extend(waiting.iter().map(|(entry, _)| entry.id));
}

fn accept(
    state: &mut JournalState,
    settings: &Settings,
    entry: &SignedEnvelope,
    facts: JournalFacts,
    past: BTreeSet<Id>,
) {
    let Some(author) = entry.envelope.author else {
        return;
    };
    let signer = (entry.envelope.signer, entry.envelope.seq);
    state.signed.insert(entry.id, signer);
    let has_quorum = matches!(
        &facts,
        JournalFacts::RoleGrant {
            quorum: Some(_),
            ..
        } | JournalFacts::RoleRevoke {
            quorum: Some(_),
            ..
        }
    );
    if has_quorum
        && let Some(digest) = quorum_digest(&entry.envelope.entry_type, &entry.envelope.facts)
    {
        state.quorum_digests.insert(entry.id, digest);
    }
    match &facts {
        JournalFacts::MemberAdmit { invite } => {
            let info = admit_info(settings, author, invite);
            state.admits.insert(entry.id, info);
        }
        JournalFacts::MemberRevoke { target, branch, .. } => {
            let removed = revoked_people(state, settings, *target, *branch);
            state.removals.insert(entry.id, removed);
        }
        JournalFacts::MemberLeave { .. } => {
            state.removals.insert(entry.id, vec![author]);
        }
        JournalFacts::PostCreate { .. } | JournalFacts::CommentCreate { .. } => {
            note_probation(state, settings, entry.id, &author, &facts);
        }
        _ => {}
    }
    state.accepted.insert(
        entry.id,
        Accepted {
            author,
            facts,
            past,
        },
    );
}

/// Remember what probation meant for this post or comment when it was made.
fn note_probation(
    state: &mut JournalState,
    settings: &Settings,
    id: Id,
    author: &Id,
    facts: &JournalFacts,
) {
    let approval_on = settings.knobs.probation_approval;
    if !approval_on && matches!(facts, JournalFacts::PostCreate { .. }) {
        state.posts_without_approval.insert(id);
    }
    let on_probation = settings.member(author).is_some_and(|m| !m.graduated);
    if approval_on && on_probation {
        state.held_when_made.insert(id);
    }
}

/// Rules that need the journal as this entry saw it.
fn check_entry(
    state: &JournalState,
    settings: &Settings,
    past: &BTreeSet<Id>,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
    identities: &Identities,
) -> Result<(), JournalError> {
    let author = entry.envelope.author.ok_or(JournalError::NotAdmin)?;
    let body_len = entry.envelope.body_len;
    match facts {
        JournalFacts::Genesis { .. } => Err(JournalError::GenesisNotFirst),
        JournalFacts::Knobs(changes) => {
            require_admin(settings, &author)?;
            check_knob_changes(settings, changes)
        }
        JournalFacts::TopicCreate { .. } => require_admin(settings, &author),
        JournalFacts::TopicUpdate { topic, .. } => {
            require_admin(settings, &author)?;
            match settings.topic(topic) {
                Some(_) => Ok(()),
                None => Err(JournalError::UnknownTopic),
            }
        }
        JournalFacts::InviteCreate { uses, .. } => {
            check_invite_create(state, settings, past, &author, *uses)
        }
        JournalFacts::MemberAdmit { invite } => check_admit(state, settings, past, &author, invite),
        JournalFacts::ModApprove { target } => {
            check_approve(state, settings, past, &author, target)
        }
        JournalFacts::InviteRevoke { invite, reason } => {
            check_invite_revoke(state, settings, past, &author, invite, reason)
        }
        JournalFacts::MemberRevoke { target, sweep, .. } => {
            check_member_revoke(settings, &author, target, *sweep)
        }
        JournalFacts::MemberLeave { .. } => check_leave(settings, &author),
        JournalFacts::PostCreate { topic } => check_post(settings, &author, topic, body_len),
        JournalFacts::CommentCreate { post } => {
            check_comment(state, settings, past, &author, post, body_len)
        }
        JournalFacts::ContentEdit { target } => {
            check_edit(state, settings, past, &author, target, body_len)
        }
        JournalFacts::StarSet { post, .. } => check_star(state, settings, past, &author, post),
        JournalFacts::ContentDelete { target } => {
            check_delete(state, settings, past, &author, target)
        }
        JournalFacts::ModPin { post, .. } | JournalFacts::ModLock { post, .. } => {
            check_post_action(state, settings, past, &author, post)
        }
        JournalFacts::ModMove { post, to_topic, .. } => {
            check_move(state, settings, past, &author, post, to_topic)
        }
        JournalFacts::ModHide { target, .. } => check_hide(state, settings, past, &author, target),
        JournalFacts::ModPrune { target, .. } => {
            check_prune(state, settings, past, &author, target)
        }
        JournalFacts::RoleGrant { target, role, .. } => {
            check_role_grant(settings, &author, target, *role)?;
            check_any_quorum(state, settings, identities, past, entry, facts)
        }
        JournalFacts::RoleRevoke { target, role, .. } => {
            check_role_revoke(settings, &author, target, *role)?;
            check_any_quorum(state, settings, identities, past, entry, facts)
        }
    }
}

/// Run the quorum check when the entry carries one (admin changes do).
fn check_any_quorum(
    state: &JournalState,
    settings: &Settings,
    identities: &Identities,
    past: &BTreeSet<Id>,
    entry: &SignedEnvelope,
    facts: &JournalFacts,
) -> Result<(), JournalError> {
    let quorum = match facts {
        JournalFacts::RoleGrant { quorum, .. } | JournalFacts::RoleRevoke { quorum, .. } => quorum,
        _ => &None,
    };
    match quorum {
        Some(quorum) => check_quorum(state, settings, identities, past, entry, quorum),
        None => Ok(()),
    }
}

fn require_admin(settings: &Settings, author: &Id) -> Result<(), JournalError> {
    match settings.is_admin(author) {
        true => Ok(()),
        false => Err(JournalError::NotAdmin),
    }
}

fn check_knob_changes(settings: &Settings, changes: &KnobChanges) -> Result<(), JournalError> {
    if let Some(level) = changes.protocol
        && u32::from(level) != u32::from(settings.knobs.protocol) + 1
    {
        return Err(JournalError::ProtocolNotNext);
    }
    let private = settings.knobs.visibility == Visibility::Private;
    if private && changes.admission == Some(Admission::Open) {
        return Err(JournalError::OpenWhilePrivate);
    }
    Ok(())
}
