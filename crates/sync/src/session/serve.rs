//! Answering what a peer asks for. Every answer covers every ID asked:
//! what we can send, and `GONE` for the rest.

use std::collections::BTreeSet;

use journal_core::Id;
use journal_core::journal::removal;
use journal_store::StoreError;

use super::Local;
use super::fetch::{MAX_LOG_ENTRIES, belongs_to};
use crate::wire::{LogHead, MAX_FRAME_BYTES, MAX_HEADS, MAX_IDS, MAX_ITEMS, Message, Part};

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
/// body named by two entries is sent once. A bad body goes as a proof.
fn bodies(ids: &[Id], local: &Local) -> Result<Vec<Message>, StoreError> {
    let state = local.store.state();
    let all = state.everything();
    let mut sent: BTreeSet<Id> = BTreeSet::new();
    let mut found = Vec::new();
    let mut gone = Vec::new();
    let mut proofs = Vec::new();
    for id in ids {
        if let Some(proof) = proof_of(id, local)? {
            proofs.push(proof);
            continue;
        }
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
    // Proofs first: a good entry may share a bad one's body, and the bad
    // one must not look sent plainly.
    let mut out = proofs;
    out.extend(
        pack(found)
            .into_iter()
            .map(|bodies| Message::Bodies { bodies }),
    );
    out.extend(gone_messages(gone));
    Ok(out)
}

/// The proof for this entry, if its body is bad and we hold it.
fn proof_of(id: &Id, local: &Local) -> Result<Option<Message>, StoreError> {
    let proofs = &local.store.state().bad_bodies;
    if proofs.binary_search_by_key(id, |p| p.entry).is_err() {
        return Ok(None);
    }
    let Some(entry) = local.store.envelope(id) else {
        return Ok(None);
    };
    let Some(hash) = entry.envelope.body_hash else {
        return Ok(None);
    };
    Ok(local.store.body(&hash)?.map(|body| Message::Proof {
        envelope: entry.to_bytes(),
        body,
    }))
}

/// One `LOG` per identity we hold, or `GONE` for those we don't.
pub(super) fn logs(identities: &[Id], local: &Local) -> Result<Vec<Message>, StoreError> {
    let mut out = Vec::new();
    let mut gone = Vec::new();
    for identity in identities {
        let mut entries = Vec::new();
        let mut size = 0;
        let mut cut_short = false;
        for entry in local.identity_store.entries(identity)? {
            let bytes = entry.to_bytes();
            let full = entries.len() >= MAX_LOG_ENTRIES || size + bytes.len() > ITEM_BUDGET;
            if !belongs_to(&entry, identity) {
                continue;
            }
            if full {
                cut_short = true;
                continue;
            }
            size += bytes.len();
            entries.push(bytes);
        }
        // Only with the whole log: else the profile it names may be left out.
        let profile = match cut_short {
            true => None,
            false => local.identity_store.profile_body(identity)?,
        };
        if entries.is_empty() {
            gone.push(*identity);
        } else {
            out.push(Message::Log {
                identity: *identity,
                entries,
                profile,
            });
        }
    }
    out.extend(gone_messages(gone));
    Ok(out)
}

/// The last entry of each member's log we hold, and whether we hold its
/// latest profile body, so the peer can ask for logs that grew (§14.4).
pub(super) fn log_heads(local: &Local) -> Result<Vec<Message>, StoreError> {
    let members = local.store.viewer().members();
    let mut heads = Vec::new();
    for member in members {
        let Some(state) = local.identities.get(&member.identity) else {
            continue;
        };
        let profile = local
            .identity_store
            .profile_body(&member.identity)?
            .is_some();
        heads.push(LogHead {
            identity: member.identity,
            head: state.head,
            profile,
        });
    }
    Ok(heads
        .chunks(MAX_HEADS)
        .map(|chunk| Message::LogHeads {
            heads: chunk.to_vec(),
        })
        .collect())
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
