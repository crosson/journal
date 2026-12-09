//! Journal links (SPEC §6.6): `jrnl:<journal>?peer=<node>&invite=…`.
//! Making them, and reading one someone gave you.

use journal_core::journal::JournalFacts;
use journal_core::{Id, invite_key};
use journal_store::JournalStore;

use crate::error::DaemonError;
use crate::hex::{from_hex, id_from_hex, id_to_hex, to_hex};
use crate::sign::random_32;
use crate::write::{Writer, write_as};

/// A join tries each peer a link names, one by one, so keep the list short.
pub const MAX_LINK_PEERS: usize = 8;

/// What a journal link says (SPEC §6.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub journal: Id,
    pub secret: Option<[u8; 32]>,
    /// Node IDs to sync with first.
    pub peers: Vec<[u8; 32]>,
    /// The invite entry, so a joiner can admit themselves before holding
    /// the journal (SPEC §6.6).
    pub entry: Option<Id>,
    /// For a fork: the journal it came from. Its members join with no
    /// invite, using the identity they have there (SPEC §7.4).
    pub from: Option<Id>,
    /// For a successor: its snapshot's last part, to fetch the snapshot by.
    pub snapshot: Option<Id>,
}

/// A link to this journal with no invite, for people already in it:
/// `jrnl:<journal>?peer=<our node>`, plus `&from=<parent>` for a fork or
/// successor, and `&snapshot=<last part>` for a successor.
pub fn share_link(store: &JournalStore, node: &[u8; 32]) -> String {
    let mut link = format!("jrnl:{}?peer={}", id_to_hex(&store.id()), to_hex(node));
    if let Some(parent) = parent_of(store) {
        link.push_str(&format!("&from={}", id_to_hex(&parent)));
    }
    link.push_str(&snapshot_part(store));
    link
}

/// The same, naming several peers: for a web join page, whose script adds
/// `&invite=…&entry=…` from its own link (SPEC §4.4).
pub fn peers_link(store: &JournalStore, peers: &[[u8; 32]]) -> String {
    let mut link = format!("jrnl:{}?", id_to_hex(&store.id()));
    let named: Vec<String> = peers
        .iter()
        .take(MAX_LINK_PEERS)
        .map(|p| format!("peer={}", to_hex(p)))
        .collect();
    link.push_str(&named.join("&"));
    if let Some(parent) = parent_of(store) {
        link.push_str(&format!("&from={}", id_to_hex(&parent)));
    }
    link.push_str(&snapshot_part(store));
    link
}

/// Make an invite for `uses` people and return its link:
/// `jrnl:<journal>?peer=<our node>&invite=<secret>&entry=<invite entry>`.
pub fn invite(writer: &mut Writer<'_>, uses: u16, node: &[u8; 32]) -> Result<String, DaemonError> {
    let secret = random_32()?;
    let facts = JournalFacts::InviteCreate {
        invite_pub: invite_key(&secret).public_key(),
        uses,
    };
    let entry = write_as(writer, &facts, None)?;
    Ok(format!(
        "jrnl:{}?peer={}&invite={}&entry={}{}",
        id_to_hex(&writer.store.id()),
        to_hex(node),
        to_hex(&secret),
        id_to_hex(&entry),
        snapshot_part(writer.store)
    ))
}

/// A link to the new volume an archived journal continues in, for its
/// members: no invite needed (SPEC §7.2). The old journal's known peers
/// are the ones likely to have it. None if it names no new volume.
pub fn volume_link(store: &JournalStore, peers: &[[u8; 32]]) -> Option<String> {
    let archive = store.viewer().archived()?;
    let next = archive.successor?;
    let mut link = format!("jrnl:{}?", id_to_hex(&next));
    for peer in peers.iter().take(MAX_LINK_PEERS) {
        link.push_str(&format!("peer={}&", to_hex(peer)));
    }
    link.push_str(&format!("from={}", id_to_hex(&store.id())));
    if let Some(end) = archive.snapshot {
        link.push_str(&format!("&snapshot={}", id_to_hex(&end)));
    }
    Some(link)
}

/// Read a journal link. Parts we don't know are skipped, for links made
/// by newer clients.
pub fn read_link(link: &str) -> Result<Link, DaemonError> {
    let bad = || DaemonError::BadLink(link.to_string());
    let rest = link.trim().strip_prefix("jrnl:").ok_or_else(bad)?;
    let (journal, query) = rest.split_once('?').unwrap_or((rest, ""));
    let journal = id_from_hex(journal).ok_or_else(bad)?;
    let mut found = Link {
        journal,
        secret: None,
        peers: Vec::new(),
        entry: None,
        from: None,
        snapshot: None,
    };
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        if let Some(value) = pair.strip_prefix("invite=") {
            found.secret = Some(bytes_32(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("peer=") {
            let peer = bytes_32(value).ok_or_else(bad)?;
            // Older links may name more; the first few are enough.
            if found.peers.len() < MAX_LINK_PEERS {
                found.peers.push(peer);
            }
        } else if let Some(value) = pair.strip_prefix("entry=") {
            found.entry = Some(id_from_hex(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("from=") {
            found.from = Some(id_from_hex(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("snapshot=") {
            found.snapshot = Some(id_from_hex(value).ok_or_else(bad)?);
        }
    }
    Ok(found)
}

fn bytes_32(hex: &str) -> Option<[u8; 32]> {
    from_hex(hex).and_then(|b| b.try_into().ok())
}

/// `&snapshot=<last part>` for a successor; nothing for others.
fn snapshot_part(store: &JournalStore) -> String {
    match &store.state().snapshot {
        Some(start) => format!("&snapshot={}", id_to_hex(&start.end)),
        None => String::new(),
    }
}

/// The journal this one was forked from, if any.
fn parent_of(store: &JournalStore) -> Option<Id> {
    let state = store.state();
    match state.accepted.get(&state.id).map(|genesis| &genesis.facts) {
        Some(JournalFacts::Genesis {
            parent: Some(parent),
            ..
        }) => Some(parent.journal),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_name_a_few_peers_at_most() {
        let journal = id_to_hex(&Id::hash_of(b"journal"));
        let naming = |n: usize| {
            let peers: Vec<String> = (0..n)
                .map(|_| format!("peer={}", "0a".repeat(32)))
                .collect();
            format!("jrnl:{journal}?{}", peers.join("&"))
        };
        let most = read_link(&naming(MAX_LINK_PEERS)).unwrap();
        assert_eq!(most.peers.len(), MAX_LINK_PEERS);
        let more = read_link(&naming(MAX_LINK_PEERS + 2)).unwrap();
        assert_eq!(more.peers.len(), MAX_LINK_PEERS, "extra peers are left out");
    }
}
