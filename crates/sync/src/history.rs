//! Fetching a fork's inherited history while joining it (SPEC §7.1). A
//! newcomer has no copy of the parent, so they take the split and all it
//! had seen from the peer. Nothing is trusted: every entry is opened and
//! checked here, and the store judges it all like anything synced.

use std::collections::{BTreeMap, BTreeSet};

use iroh::endpoint::{RecvStream, SendStream};
use journal_core::journal::{JournalFacts, read_journal_facts};
use journal_core::{Id, SignedEnvelope, open_envelope};

use crate::net::{NetError, read, write};
use crate::session::{MAX_LOG_ENTRIES, belongs_to};
use crate::wire::{MAX_IDS, MAX_LOGS, Message, Part};

/// Most entries we take as one fork's history. Beyond this, join the
/// parent some other way first.
pub const MAX_HISTORY_ENTRIES: usize = 1_000_000;

/// A fork's inherited history, as the peer sent it.
pub struct History {
    pub entries: Vec<SignedEnvelope>,
    pub bodies: Vec<Vec<u8>>,
    pub logs: Vec<Vec<SignedEnvelope>>,
}

/// The history up to `split`: entries, then their bodies, then the
/// identity logs needed to check them.
pub(crate) async fn fetch_history(
    send: &mut SendStream,
    recv: &mut RecvStream,
    split: &[Id],
) -> Result<History, NetError> {
    let entries = fetch_entries(send, recv, split).await?;
    let bodies = fetch_bodies(send, recv, &entries).await?;
    let logs = fetch_logs(send, recv, &entries).await?;
    Ok(History {
        entries,
        bodies,
        logs,
    })
}

/// Walk back from the split: each entry's parents, and an older fork's
/// split from its genesis, until nothing is left to ask.
async fn fetch_entries(
    send: &mut SendStream,
    recv: &mut RecvStream,
    split: &[Id],
) -> Result<Vec<SignedEnvelope>, NetError> {
    let mut have: BTreeMap<Id, SignedEnvelope> = BTreeMap::new();
    let mut todo: BTreeSet<Id> = split.iter().copied().collect();
    while !todo.is_empty() {
        let batch: Vec<Id> = todo.iter().take(MAX_IDS).copied().collect();
        for id in &batch {
            todo.remove(id);
        }
        write(
            send,
            &[Message::Want {
                part: Part::Envelope,
                ids: batch.clone(),
            }],
        )
        .await?;
        for entry in entry_answers(recv, &batch).await? {
            for next in links_of(&entry) {
                if !have.contains_key(&next) {
                    todo.insert(next);
                }
            }
            have.insert(entry.id, entry);
        }
        todo.retain(|id| !have.contains_key(id));
        if have.len() + todo.len() > MAX_HISTORY_ENTRIES {
            return Err(NetError::BadStart("a history that is too long"));
        }
    }
    Ok(have.into_values().collect())
}

/// What an entry points back to: its parents, or a fork genesis's split.
fn links_of(entry: &SignedEnvelope) -> Vec<Id> {
    let mut links = entry.envelope.parents.clone();
    if let Ok(JournalFacts::Genesis {
        parent: Some(older),
        ..
    }) = read_journal_facts(&entry.envelope)
    {
        links.extend(older.split);
    }
    links
}

/// The answers to one `WANT` of envelopes: every one, or we stop.
async fn entry_answers(
    recv: &mut RecvStream,
    asked: &[Id],
) -> Result<Vec<SignedEnvelope>, NetError> {
    let mut waiting: BTreeSet<Id> = asked.iter().copied().collect();
    let mut found = Vec::new();
    while !waiting.is_empty() {
        match read(recv).await?.ok_or(NetError::Refused)? {
            Message::Peers { .. } => {}
            Message::Entries { envelopes } => {
                for bytes in envelopes {
                    let entry = open_envelope(&bytes)
                        .map_err(|_| NetError::BadStart("a forged history entry"))?;
                    if !waiting.remove(&entry.id) {
                        return Err(NetError::BadStart("an entry we never asked for"));
                    }
                    found.push(entry);
                }
            }
            Message::Gone { .. } => {
                return Err(NetError::BadStart("they lack part of the history"));
            }
            _ => return Err(NetError::BadStart("a message out of order")),
        }
    }
    Ok(found)
}

/// Bodies of entries that have one. Some may be gone (deleted or pruned);
/// the store says later whether one that is gone was needed.
async fn fetch_bodies(
    send: &mut SendStream,
    recv: &mut RecvStream,
    entries: &[SignedEnvelope],
) -> Result<Vec<Vec<u8>>, NetError> {
    let with_body: Vec<(Id, Id)> = entries
        .iter()
        .filter_map(|e| e.envelope.body_hash.map(|hash| (e.id, hash)))
        .collect();
    let mut found = Vec::new();
    for chunk in with_body.chunks(MAX_IDS) {
        let ids: Vec<Id> = chunk.iter().map(|(id, _)| *id).collect();
        write(
            send,
            &[Message::Want {
                part: Part::Body,
                ids,
            }],
        )
        .await?;
        found.extend(body_answers(recv, chunk).await?);
    }
    Ok(found)
}

/// The answers to one `WANT` of bodies. One body may answer for several
/// entries that name it.
async fn body_answers(recv: &mut RecvStream, asked: &[(Id, Id)]) -> Result<Vec<Vec<u8>>, NetError> {
    let mut waiting: BTreeMap<Id, Id> = asked.iter().copied().collect();
    let mut found = Vec::new();
    while !waiting.is_empty() {
        match read(recv).await?.ok_or(NetError::Refused)? {
            Message::Peers { .. } => {}
            Message::Bodies { bodies } => {
                for bytes in bodies {
                    let hash = Id::hash_of(&bytes);
                    let before = waiting.len();
                    waiting.retain(|_, wanted| *wanted != hash);
                    if waiting.len() == before {
                        return Err(NetError::BadStart("a body we never asked for"));
                    }
                    found.push(bytes);
                }
            }
            Message::Gone { ids } => {
                for id in ids {
                    waiting.remove(&id);
                }
            }
            _ => return Err(NetError::BadStart("a message out of order")),
        }
    }
    Ok(found)
}

/// Identity logs of everyone the history needs: authors, and admins who
/// approved a quorum action.
async fn fetch_logs(
    send: &mut SendStream,
    recv: &mut RecvStream,
    entries: &[SignedEnvelope],
) -> Result<Vec<Vec<SignedEnvelope>>, NetError> {
    let people: Vec<Id> = people_in(entries).into_iter().collect();
    let mut logs = Vec::new();
    for chunk in people.chunks(MAX_LOGS) {
        write(
            send,
            &[Message::WantLog {
                identities: chunk.to_vec(),
            }],
        )
        .await?;
        logs.extend(log_answers(recv, chunk).await?);
    }
    Ok(logs)
}

fn people_in(entries: &[SignedEnvelope]) -> BTreeSet<Id> {
    let mut people = BTreeSet::new();
    for entry in entries {
        people.extend(entry.envelope.author);
        let quorum = match read_journal_facts(&entry.envelope) {
            Ok(
                JournalFacts::RoleGrant { quorum, .. } | JournalFacts::RoleRevoke { quorum, .. },
            ) => quorum,
            Ok(JournalFacts::Archive { quorum, .. }) => Some(quorum),
            _ => None,
        };
        for approval in quorum.iter().flat_map(|q| &q.approvals) {
            people.insert(approval.admin);
        }
    }
    people
}

/// The answers to one `WANTLOG`. A log they lack just doesn't come.
async fn log_answers(
    recv: &mut RecvStream,
    asked: &[Id],
) -> Result<Vec<Vec<SignedEnvelope>>, NetError> {
    let mut waiting: BTreeSet<Id> = asked.iter().copied().collect();
    let mut logs = Vec::new();
    while !waiting.is_empty() {
        match read(recv).await?.ok_or(NetError::Refused)? {
            Message::Peers { .. } => {}
            Message::Log { identity, entries } if waiting.remove(&identity) => {
                if entries.len() > MAX_LOG_ENTRIES {
                    return Err(NetError::BadStart("a log that is too long"));
                }
                let mut log = Vec::with_capacity(entries.len());
                for bytes in entries {
                    let entry = open_envelope(&bytes)
                        .map_err(|_| NetError::BadStart("a forged log entry"))?;
                    if !belongs_to(&entry, &identity) {
                        return Err(NetError::BadStart("a log entry from another log"));
                    }
                    log.push(entry);
                }
                logs.push(log);
            }
            Message::Gone { ids } => {
                for id in ids {
                    waiting.remove(&id);
                }
            }
            _ => return Err(NetError::BadStart("a message out of order")),
        }
    }
    Ok(logs)
}
