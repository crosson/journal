//! What we ask a peer for, and checking what comes back. We only take what
//! we asked for: entries first, then identity logs, then bodies.

use std::collections::{BTreeMap, BTreeSet};

use journal_core::{Id, SignedEnvelope, open_envelope};
use journal_store::Verdict;

use super::order::{bodies_in_order, needed_identities};
use super::{Local, Misbehavior, SessionError};
use crate::wire::{MAX_IDS, MAX_LOGS, Message, Part};

/// Most entries one identity log may hold (SPEC §14.4).
pub const MAX_LOG_ENTRIES: usize = 1000;

/// More refused entries than this in one session ends it (SPEC §14.9).
pub const MAX_REFUSED: usize = 1000;

#[derive(Default)]
pub(super) struct Fetch {
    /// Envelopes to ask for once nothing else is outstanding.
    to_ask: BTreeSet<Id>,
    asked_envelopes: BTreeSet<Id>,
    asked_logs: BTreeSet<Id>,
    /// Asked for bodies: entry ID to body hash, and back again.
    asked_bodies: BTreeMap<Id, Id>,
    asked_hashes: BTreeMap<Id, Vec<Id>>,
    /// Logs and bodies asked for this session, so we never ask twice.
    logs_tried: BTreeSet<Id>,
    bodies_tried: BTreeSet<Id>,
    refused: usize,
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
        let logs: Vec<Id> = needed_identities(local)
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
            for entry in entries {
                self.asked_bodies.remove(&entry);
            }
        }
        local.store.add_batch(&[], bodies, &local.identities)?;
        Ok(())
    }

    /// The peer won't send these: deleted, pruned, or not there.
    pub(super) fn take_gone(&mut self, ids: &[Id]) -> Result<(), SessionError> {
        for id in ids {
            let was_asked =
                self.asked_envelopes.remove(id) | self.forget_body(id) | self.asked_logs.remove(id);
            if !was_asked {
                return Err(Misbehavior::Unsolicited.into());
            }
        }
        Ok(())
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

    pub(super) fn take_log(
        &mut self,
        identity: Id,
        entries: &[Vec<u8>],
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
        if local.identity_store.add_many(&log)? > 0 {
            local.identities = local.identity_store.load_all()?;
            local.store.recheck(&local.identities)?;
        }
        Ok(())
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
