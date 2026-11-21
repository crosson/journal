//! Fetching a successor's snapshot while joining it (SPEC §6.6, §7.3).
//! The link names the last part; each part's `prev` leads back to the
//! genesis. Nothing is trusted: each step is checked here, and the store
//! checks the whole snapshot again.

use iroh::endpoint::{RecvStream, SendStream};
use journal_core::limits::MAX_SNAPSHOT_PARTS;
use journal_core::registry::JOURNAL_SNAPSHOT;
use journal_core::{Id, SignedEnvelope};

use crate::history::entry_answers;
use crate::net::{NetError, write};
use crate::wire::{Message, Part};

/// The parts, first to last, ending at `last`.
pub(crate) async fn fetch_snapshot(
    send: &mut SendStream,
    recv: &mut RecvStream,
    genesis: &SignedEnvelope,
    last: Id,
) -> Result<Vec<SignedEnvelope>, NetError> {
    let mut parts = Vec::new();
    let mut next = last;
    while next != genesis.id {
        if parts.len() == usize::from(MAX_SNAPSHOT_PARTS) {
            return Err(NetError::BadStart("a snapshot that is too long"));
        }
        let part = fetch_one(send, recv, next).await?;
        if !is_part_of(&part, genesis) {
            return Err(NetError::BadStart("not a part of this snapshot"));
        }
        next = part
            .envelope
            .prev
            .ok_or(NetError::BadStart("a snapshot part with no prev"))?;
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(NetError::BadStart("the link names no snapshot"));
    }
    parts.reverse();
    Ok(parts)
}

async fn fetch_one(
    send: &mut SendStream,
    recv: &mut RecvStream,
    id: Id,
) -> Result<SignedEnvelope, NetError> {
    let want = Message::Want {
        part: Part::Envelope,
        ids: vec![id],
    };
    write(send, &[want]).await?;
    entry_answers(recv, &[id])
        .await?
        .pop()
        .ok_or(NetError::BadStart("they lack the snapshot"))
}

/// Signed by the genesis's device, in its journal, as a snapshot.
fn is_part_of(entry: &SignedEnvelope, genesis: &SignedEnvelope) -> bool {
    entry.envelope.log == Some(genesis.id)
        && entry.envelope.entry_type == JOURNAL_SNAPSHOT
        && entry.envelope.signer == genesis.envelope.signer
        && entry.envelope.author == genesis.envelope.author
}
