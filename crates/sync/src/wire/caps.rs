//! The size and count caps every message must keep, both ways.

use journal_core::keys::SIGNATURE_LEN;
use journal_core::limits::{MAX_ENTRY_BYTES, MAX_PROFILE_BODY_BYTES};

use super::{
    MAX_HEADS, MAX_IDS, MAX_ITEMS, MAX_LOGS, MAX_PEERS, MAX_RECONCILE_BYTES, MAX_VERSIONS, Message,
    WireError,
};

const MAX_ENVELOPE_BYTES: usize = MAX_ENTRY_BYTES + SIGNATURE_LEN;

/// Check every list and every item in a message against its cap.
pub(crate) fn check_caps(message: &Message) -> Result<(), WireError> {
    match message {
        Message::Hello { versions } => count(versions.len(), MAX_VERSIONS),
        Message::Reconcile { data } => size(data, MAX_RECONCILE_BYTES),
        Message::Want { ids, .. } | Message::Gone { ids } | Message::Announce { ids } => {
            count(ids.len(), MAX_IDS)
        }
        Message::Entries { envelopes } => items(envelopes, MAX_ENVELOPE_BYTES),
        Message::Bodies { bodies } => items(bodies, MAX_ENTRY_BYTES),
        Message::WantLog { identities } => count(identities.len(), MAX_LOGS),
        Message::Log {
            entries, profile, ..
        } => {
            items(entries, MAX_ENVELOPE_BYTES)?;
            match profile {
                Some(body) => items(std::slice::from_ref(body), MAX_PROFILE_BODY_BYTES),
                None => Ok(()),
            }
        }
        Message::LogHeads { heads } => count(heads.len(), MAX_HEADS),
        Message::Peers { nodes } => count(nodes.len(), MAX_PEERS),
        Message::Proof { envelope, body } => {
            size(envelope, MAX_ENVELOPE_BYTES)?;
            size(body, MAX_ENTRY_BYTES)
        }
        Message::Auth { log, admit, .. } => {
            items(log, MAX_ENVELOPE_BYTES)?;
            match admit {
                Some(entry) => items(std::slice::from_ref(entry), MAX_ENVELOPE_BYTES),
                None => Ok(()),
            }
        }
        Message::Bye
        | Message::Done
        | Message::Challenge { .. }
        | Message::Subscribe { .. }
        | Message::Subscribed
        | Message::NoJournal
        | Message::Unsubscribe => Ok(()),
    }
}

fn count(n: usize, max: usize) -> Result<(), WireError> {
    if n > max {
        return Err(WireError::TooMany);
    }
    Ok(())
}

fn size(bytes: &[u8], max: usize) -> Result<(), WireError> {
    if bytes.len() > max {
        return Err(WireError::TooBig);
    }
    Ok(())
}

/// No empty items: an empty envelope or body is never real.
fn items(list: &[Vec<u8>], max_each: usize) -> Result<(), WireError> {
    count(list.len(), MAX_ITEMS)?;
    for item in list {
        size(item, max_each)?;
        if item.is_empty() {
            return Err(WireError::TooBig);
        }
    }
    Ok(())
}
