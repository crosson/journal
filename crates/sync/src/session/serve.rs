//! Answering what a peer asks for. Every answer covers every ID asked:
//! what we can send, and `GONE` for the rest.

use std::collections::BTreeSet;

use journal_core::Id;
use journal_core::journal::removal;
use journal_store::StoreError;

use super::Local;
use super::fetch::{MAX_LOG_ENTRIES, belongs_to};
use crate::wire::{MAX_FRAME_BYTES, MAX_IDS, MAX_ITEMS, Message, Part};

/// Room left in a message for its items, keeping some for the rest.
const ITEM_BUDGET: usize = MAX_FRAME_BYTES - 16 * 1024;

pub(super) fn want(part: Part, ids: &[Id], local: &Local) -> Result<Vec<Message>, StoreError> {
    match part {
        Part::Envelope => Ok(envelopes(ids, local)),
        Part::Body => bodies(ids, local),
    }
}

fn envelopes(ids: &[Id], local: &Local) -> Vec<Message> {
    let mut found = Vec::new();
    let mut gone = Vec::new();
    for id in ids {
        match local.store.envelope(id) {
            Some(entry) => found.push(entry.to_bytes()),
            None => gone.push(*id),
        }
    }
    let mut out: Vec<Message> = pack(found)
        .into_iter()
        .map(|envelopes| Message::Entries { envelopes })
        .collect();
    out.extend(gone_messages(gone));
    out
}

/// Bodies by entry ID. Deleted or pruned ones are gone (SPEC §14.6). One
/// body named by two entries is sent once.
fn bodies(ids: &[Id], local: &Local) -> Result<Vec<Message>, StoreError> {
    let state = local.store.state();
    let all = state.everything();
    let mut sent: BTreeSet<Id> = BTreeSet::new();
    let mut found = Vec::new();
    let mut gone = Vec::new();
    for id in ids {
        let hash = local.store.envelope(id).and_then(|e| e.envelope.body_hash);
        let bytes = match hash {
            Some(_) if removal(state, id, &all).is_some() => None,
            Some(hash) => local.store.body(&hash)?.map(|bytes| (hash, bytes)),
            None => None,
        };
        match bytes {
            Some((hash, bytes)) => {
                if sent.insert(hash) {
                    found.push(bytes);
                }
            }
            None => gone.push(*id),
        }
    }
    let mut out: Vec<Message> = pack(found)
        .into_iter()
        .map(|bodies| Message::Bodies { bodies })
        .collect();
    out.extend(gone_messages(gone));
    Ok(out)
}

/// One `LOG` per identity we hold, or `GONE` for those we don't.
pub(super) fn logs(identities: &[Id], local: &Local) -> Result<Vec<Message>, StoreError> {
    let mut out = Vec::new();
    let mut gone = Vec::new();
    for identity in identities {
        let mut entries = Vec::new();
        let mut size = 0;
        for entry in local.identity_store.entries(identity)? {
            let bytes = entry.to_bytes();
            let full = entries.len() >= MAX_LOG_ENTRIES || size + bytes.len() > ITEM_BUDGET;
            if !belongs_to(&entry, identity) || full {
                continue;
            }
            size += bytes.len();
            entries.push(bytes);
        }
        if entries.is_empty() {
            gone.push(*identity);
        } else {
            out.push(Message::Log {
                identity: *identity,
                entries,
            });
        }
    }
    out.extend(gone_messages(gone));
    Ok(out)
}

fn gone_messages(ids: Vec<Id>) -> Vec<Message> {
    ids.chunks(MAX_IDS)
        .map(|chunk| Message::Gone {
            ids: chunk.to_vec(),
        })
        .collect()
}

/// Split items into groups that each fit in one message.
fn pack(items: Vec<Vec<u8>>) -> Vec<Vec<Vec<u8>>> {
    let mut groups: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut size = 0;
    for item in items {
        let fits = groups
            .last()
            .is_some_and(|group| group.len() < MAX_ITEMS && size + item.len() <= ITEM_BUDGET);
        if !fits {
            groups.push(Vec::new());
            size = 0;
        }
        size += item.len();
        if let Some(group) = groups.last_mut() {
            group.push(item);
        }
    }
    groups
}
