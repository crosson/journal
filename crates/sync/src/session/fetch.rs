//! What we ask a peer for, and checking what comes back. We only take what
//! we asked for: entries first, then identity logs, then bodies.

use std::collections::{BTreeMap, BTreeSet};

use journal_core::{Id, SignedEnvelope, open_envelope};
use journal_store::{ProfileTaken, Verdict};

use super::order::{bodies_in_order, needed_identities};
use super::{Local, Misbehavior, SessionError};
use crate::wire::{LogHead, MAX_IDS, MAX_LOGS, Message, Part};

/// Most entries one identity log may hold (SPEC §14.4).
pub const MAX_LOG_ENTRIES: usize = 1000;

/// More refused entries than this in one session ends it (SPEC §14.9).
pub const MAX_REFUSED: usize = 1000;

/// More proofs than this in one session ends it.
pub const MAX_PROOFS: usize = 64;

#[derive(Default)]
pub(super) struct Fetch {
    /// Envelopes to ask for once nothing else is outstanding.
    to_ask: BTreeSet<Id>,
    asked_envelopes: BTreeSet<Id>,
    asked_logs: BTreeSet<Id>,
    /// Asked for bodies: entry ID to body hash, and back again.
    asked_bodies: BTreeMap<Id, Id>,
    asked_hashes: BTreeMap<Id, Vec<Id>>,
    /// Logs we hold that grew on the peer's side (SPEC §14.4).
    stale_logs: BTreeSet<Id>,
    /// Logs and bodies asked for this session, so we never ask twice.
    logs_tried: BTreeSet<Id>,
    bodies_tried: BTreeSet<Id>,
    refused: usize,
    /// Bodies that came plainly, by hash, with the entries we asked them
    /// for. Honest peers send a bad body only as a proof (SPEC §9.7).
    plain_bodies: BTreeMap<Id, Vec<Id>>,
    proofs: usize,
    /// Looked for newer logs on our disk: once a session is enough.
    reloaded: bool,
}

impl Fetch {
    pub(super) fn is_idle(&self) -> bool {
        self.to_ask.is_empty() && !self.busy()
    }

    fn busy(&self) -> bool {
        !self.asked_envelopes.is_empty()
            || !self.asked_logs.is_empty()
            || !self.asked_bodies.is_empty()
    }

    pub(super) fn queue_envelopes(&mut self, ids: &[Id]) {
        self.to_ask.extend(ids);
    }

    /// Once everything asked has come, ask for the next thing we lack.
    pub(super) fn next_wants(&mut self, local: &Local) -> Result<Vec<Message>, SessionError> {
        if self.busy() {
            return Ok(Vec::new());
        }
        let envelopes = self.envelopes_to_ask(local);
        if !envelopes.is_empty() {
            self.asked_envelopes.extend(&envelopes);
            return Ok(wants(Part::Envelope, &envelopes));
        }
        let mut logs: BTreeSet<Id> = needed_identities(local).into_iter().collect();
        logs.extend(std::mem::take(&mut self.stale_logs));
        let logs: Vec<Id> = logs
            .into_iter()
            .filter(|id| !self.logs_tried.contains(id))
            .collect();
        if !logs.is_empty() {
            self.logs_tried.extend(&logs);
            self.asked_logs.extend(&logs);
            return Ok(logs
                .chunks(MAX_LOGS)
                .map(|ids| Message::WantLog {
                    identities: ids.to_vec(),
                })
                .collect());
        }
        let bodies: Vec<(Id, Id)> = bodies_in_order(local)
            .into_iter()
            .filter(|(entry, _)| !self.bodies_tried.contains(entry))
            .collect();
        let entries: Vec<Id> = bodies.iter().map(|(entry, _)| *entry).collect();
        self.bodies_tried.extend(&entries);
        for (entry, hash) in bodies {
            self.asked_bodies.insert(entry, hash);
            self.asked_hashes.entry(hash).or_default().push(entry);
        }
        Ok(wants(Part::Body, &entries))
    }

    /// Queued envelopes we don't hold, and never refused before.
    fn envelopes_to_ask(&mut self, local: &Local) -> Vec<Id> {
        let refused: BTreeSet<Id> = local.store.refused().iter().map(|e| e.id).collect();
        let queued = std::mem::take(&mut self.to_ask);
        queued
            .into_iter()
            .filter(|id| !local.store.knows(id) && !refused.contains(id))
            .collect()
    }

    pub(super) fn take_entries(
        &mut self,
        envelopes: &[Vec<u8>],
        local: &mut Local,
    ) -> Result<(), SessionError> {
        let mut entries = Vec::with_capacity(envelopes.len());
        for bytes in envelopes {
            let entry = open_envelope(bytes).map_err(|_| Misbehavior::Forged)?;
            if !self.asked_envelopes.remove(&entry.id) {
                return Err(Misbehavior::Unsolicited.into());
            }
            entries.push(entry);
        }
        let batch = local.store.add_batch(&entries, &[], &local.identities)?;
        let refused = batch
            .entries
            .iter()
            .filter(|v| matches!(v, Verdict::Refused(_)))
            .count();
        self.refused += refused;
        if self.refused > MAX_REFUSED {
            return Err(Misbehavior::TooManyRefused.into());
        }
        Ok(())
    }

    pub(super) fn take_bodies(
        &mut self,
        bodies: &[Vec<u8>],
        local: &mut Local,
    ) -> Result<(), SessionError> {
        for bytes in bodies {
            let hash = Id::hash_of(bytes);
            let entries = self
                .asked_hashes
                .remove(&hash)
                .ok_or(Misbehavior::Unsolicited)?;
            for entry in &entries {
                self.asked_bodies.remove(entry);
            }
            self.plain_bodies.entry(hash).or_default().extend(entries);
        }
        local.store.add_batch(&[], bodies, &local.identities)?;
        Ok(())
    }

    /// A body sent plainly that turned out bad, now or after later entries.
    /// A body shared by a good entry may honestly come plainly for that one.
    /// We end the session but don't blame the peer: it may not have been
    /// able to judge the body yet (say it lacks the entry's parent).
    pub(super) fn check_plain_bodies(&self, local: &Local) -> Result<(), SessionError> {
        let proofs = &local.store.state().bad_bodies;
        let bad = |id: &Id| proofs.binary_search_by_key(id, |p| p.entry).is_ok();
        let all_bad = |entries: &Vec<Id>| !entries.is_empty() && entries.iter().all(bad);
        match self.plain_bodies.values().any(all_bad) {
            true => Err(SessionError::PlainBadBody),
            false => Ok(()),
        }
    }

    /// A bad-body proof (SPEC §9.7). We check it ourselves: a body that
    /// turns out fine was a false proof. One we can't judge yet waits.
    pub(super) fn take_proof(
        &mut self,
        envelope: &[u8],
        body: &[u8],
        local: &mut Local,
    ) -> Result<(), SessionError> {
        let entry = open_envelope(envelope).map_err(|_| Misbehavior::Forged)?;
        if entry.envelope.body_hash != Some(Id::hash_of(body)) {
            return Err(Misbehavior::Forged.into());
        }
        // Proofs for bodies we asked for are already bounded by our asks.
        if !self.forget_body(&entry.id) {
            self.proofs += 1;
            if self.proofs > MAX_PROOFS {
                return Err(Misbehavior::TooManyProofs.into());
            }
        }
        let id = entry.id;
        local
            .store
            .add_batch(&[entry], &[body.to_vec()], &local.identities)?;
        // A hidden entry stays valid with a bad body, so check the body too.
        let state = local.store.state();
        let is_proof = state.bad_bodies.iter().any(|p| p.entry == id);
        if state.accepted.contains_key(&id) && !is_proof {
            return Err(Misbehavior::FalseProof.into());
        }
        Ok(())
    }

    /// The peer won't send these: deleted, pruned, or not there.
    pub(super) fn take_gone(&mut self, ids: &[Id]) -> Result<(), SessionError> {
        for id in ids {
            let was_asked = self.asked_envelopes.remove(id)
                | self.forget_body(id)
                | self.asked_logs.remove(id)
                | self.forget_plain(id);
            if !was_asked {
                return Err(Misbehavior::Unsolicited.into());
            }
        }
        Ok(())
    }

    /// A shared body came for another entry; the peer says this one is
    /// gone. False if no plain body came for it.
    fn forget_plain(&mut self, entry: &Id) -> bool {
        let mut found = false;
        for entries in self.plain_bodies.values_mut() {
            let before = entries.len();
            entries.retain(|e| e != entry);
            found |= entries.len() != before;
        }
        found
    }

    /// Stop waiting for this entry's body. False if we weren't.
    fn forget_body(&mut self, entry: &Id) -> bool {
        let Some(hash) = self.asked_bodies.remove(entry) else {
            return false;
        };
        if let Some(list) = self.asked_hashes.get_mut(&hash) {
            list.retain(|e| e != entry);
            if list.is_empty() {
                self.asked_hashes.remove(&hash);
            }
        }
        true
    }

    /// The peer's log heads: note each log we hold whose head we lack, or
    /// whose latest profile body we lack and they have. Logs we don't hold
    /// are fetched when needed instead.
    pub(super) fn take_heads(
        &mut self,
        heads: &[LogHead],
        local: &mut Local,
    ) -> Result<(), SessionError> {
        let mut differs = false;
        for head in heads {
            let Some(known) = local.identities.get(&head.identity) else {
                continue;
            };
            let known = known.head;
            // Same head as we read: we hold it. Reading the log file to
            // check, for every member on every sync, was too slow.
            let behind = known != head.head && !holds(local, head)?;
            let lacks_profile =
                head.profile && local.identity_store.profile_body(&head.identity)?.is_none();
            if behind || lacks_profile {
                self.stale_logs.insert(head.identity);
            }
            differs |= known != head.head && !behind;
        }
        if differs && !self.reloaded {
            self.reloaded = true;
            load_newer_logs(local)?;
        }
        Ok(())
    }

    pub(super) fn take_log(
        &mut self,
        identity: Id,
        entries: &[Vec<u8>],
        profile: Option<&[u8]>,
        local: &mut Local,
    ) -> Result<(), SessionError> {
        if !self.asked_logs.remove(&identity) {
            return Err(Misbehavior::Unsolicited.into());
        }
        if entries.len() > MAX_LOG_ENTRIES {
            return Err(Misbehavior::LogTooLong.into());
        }
        let mut log = Vec::with_capacity(entries.len());
        for bytes in entries {
            let entry = open_envelope(bytes).map_err(|_| Misbehavior::Forged)?;
            if !belongs_to(&entry, &identity) {
                return Err(Misbehavior::NotInLog.into());
            }
            log.push(entry);
        }
        local.identity_store.add_many(&log)?;
        load_newer_logs(local)?;
        if let Some(body) = profile {
            take_profile(identity, body, local)?;
        }
        Ok(())
    }
}

/// Journals share the identity folder, so another one's sync may have
/// saved a newer log than this one has read.
/// Does our saved copy of this log hold the peer's head?
fn holds(local: &Local, head: &LogHead) -> Result<bool, SessionError> {
    let ours = local.identity_store.entries(&head.identity)?;
    Ok(ours.iter().any(|e| e.id == head.head))
}

pub(super) fn load_newer_logs(local: &mut Local) -> Result<(), SessionError> {
    let newer = local.identity_store.load_all()?;
    if newer != local.identities {
        local.identities = newer;
        local.store.recheck(&local.identities)?;
    }
    Ok(())
}

/// A profile body that came with its log. Old or badly worded ones are
/// simply not kept; one that no profile in the log names is misbehavior.
fn take_profile(identity: Id, body: &[u8], local: &mut Local) -> Result<(), SessionError> {
    match local.identity_store.add_profile(&identity, body)? {
        ProfileTaken::NotInLog => Err(Misbehavior::NotInLog.into()),
        ProfileTaken::Kept => {
            // The index shows names, so it must hear of the change.
            local.store.profile_changed();
            Ok(())
        }
        ProfileTaken::Old | ProfileTaken::BadWords => Ok(()),
    }
}

/// An identity log holds its inception and entries that name it.
pub(crate) fn belongs_to(entry: &SignedEnvelope, identity: &Id) -> bool {
    entry.envelope.entry_type.starts_with("id.")
        && (entry.id == *identity || entry.envelope.log == Some(*identity))
}

fn wants(part: Part, ids: &[Id]) -> Vec<Message> {
    ids.chunks(MAX_IDS)
        .map(|chunk| Message::Want {
            part,
            ids: chunk.to_vec(),
        })
        .collect()
}
