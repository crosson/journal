//! The peers we know for one journal (SPEC §14.2): at most 64. A peer we
//! can't reach is kept, not forgotten: it may be a laptop that is asleep.
//! The schedule tries it less often instead. When the list is full, a new
//! peer takes the place of the one that missed most, but never of one we
//! reached last time, so made-up IDs can't push out good peers.

use std::net::SocketAddr;

use crate::live::Peer;

/// Most peers kept per journal.
pub const MAX_KNOWN: usize = 64;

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
        if self.list.len() >= MAX_KNOWN && !self.drop_most_missed() {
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

    /// We failed to reach this peer. Returns its misses in a row now.
    pub fn missed(&mut self, id: &Peer) -> u8 {
        match self.list.iter_mut().find(|p| p.id == *id) {
            Some(known) => {
                known.misses = known.misses.saturating_add(1);
                known.misses
            }
            None => 0,
        }
    }

    /// Make room by dropping the peer that missed most. False if every
    /// peer was reached last time: those are never pushed out.
    fn drop_most_missed(&mut self) -> bool {
        let worst = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, p)| p.misses > 0)
            .max_by_key(|(_, p)| p.misses)
            .map(|(at, _)| at);
        match worst {
            Some(at) => {
                self.list.remove(at);
                true
            }
            None => false,
        }
    }

    pub fn all(&self) -> &[KnownPeer] {
        &self.list
    }

    pub fn ids(&self) -> Vec<Peer> {
        self.list.iter().map(|p| p.id).collect()
    }

    /// Put back one read from disk, misses and all.
    pub fn restore(&mut self, peer: KnownPeer) {
        if self.add(peer.id, peer.addr)
            && let Some(known) = self.list.iter_mut().find(|p| p.id == peer.id)
        {
            known.misses = peer.misses;
        }
    }
}
