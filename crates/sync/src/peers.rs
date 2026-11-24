//! The peers we know for one journal (SPEC §14.2): at most 64, and one we
//! fail to reach a few times in a row is forgotten. When full, new peers
//! wait for a free slot, so a flood of made-up IDs can't push out good ones.

use std::net::SocketAddr;

use crate::live::Peer;

/// Most peers kept per journal.
pub const MAX_KNOWN: usize = 64;

/// Misses in a row before a peer is forgotten.
pub const MAX_MISSES: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownPeer {
    pub id: Peer,
    /// Where we last reached it, if we know.
    pub addr: Option<SocketAddr>,
    /// Failed tries since the last success.
    pub misses: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownPeers {
    list: Vec<KnownPeer>,
}

impl KnownPeers {
    pub fn new() -> KnownPeers {
        KnownPeers::default()
    }

    /// Remember a peer. A new address replaces an old one. False if there
    /// was no room.
    pub fn add(&mut self, id: Peer, addr: Option<SocketAddr>) -> bool {
        if let Some(known) = self.list.iter_mut().find(|p| p.id == id) {
            if addr.is_some() {
                known.addr = addr;
            }
            return true;
        }
        if self.list.len() >= MAX_KNOWN {
            return false;
        }
        self.list.push(KnownPeer {
            id,
            addr,
            misses: 0,
        });
        true
    }

    /// We reached this peer.
    pub fn reached(&mut self, id: &Peer) {
        if let Some(known) = self.list.iter_mut().find(|p| p.id == *id) {
            known.misses = 0;
        }
    }

    /// We failed to reach this peer. It is forgotten after a few in a row.
    pub fn missed(&mut self, id: &Peer) {
        if let Some(known) = self.list.iter_mut().find(|p| p.id == *id) {
            known.misses = known.misses.saturating_add(1);
        }
        self.list.retain(|p| p.misses < MAX_MISSES);
    }

    pub fn all(&self) -> &[KnownPeer] {
        &self.list
    }

    pub fn ids(&self) -> Vec<Peer> {
        self.list.iter().map(|p| p.id).collect()
    }

    /// Put back one read from disk, misses and all.
    pub fn restore(&mut self, peer: KnownPeer) {
        if peer.misses < MAX_MISSES
            && self.add(peer.id, peer.addr)
            && let Some(known) = self.list.iter_mut().find(|p| p.id == peer.id)
        {
            known.misses = peer.misses;
        }
    }
}
