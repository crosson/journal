//! Who to sync with next, and when. Plain logic with times passed in, so
//! the limits are easy to test.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use journal_core::Id;

use crate::wire::NODE_ID_LEN;

/// A peer, by iroh node ID.
pub type Peer = [u8; NODE_ID_LEN];

/// Tries per announce: the peer that passed it on may still be fetching it.
pub const MAX_TRIES: u8 = 3;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Gap between two syncs with one peer.
    pub cooldown: Duration,
    /// How long a misbehaving peer is ignored.
    pub block_for: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            cooldown: Duration::from_secs(10),
            block_for: Duration::from_secs(60 * 60),
        }
    }
}

/// Why we want to sync with a peer.
#[derive(Debug, Default)]
struct Want {
    /// Announced IDs we still lack. Empty: a plain re-sync.
    ids: BTreeSet<Id>,
    tries: u8,
}

#[derive(Debug, Default)]
pub struct Schedule {
    limits: Limits,
    known: BTreeSet<Peer>,
    wants: BTreeMap<Peer, Want>,
    busy: BTreeSet<Peer>,
    last: BTreeMap<Peer, Instant>,
    blocked: BTreeMap<Peer, Instant>,
}

impl Schedule {
    pub fn new(limits: Limits) -> Schedule {
        Schedule {
            limits,
            ..Schedule::default()
        }
    }

    pub fn add_peer(&mut self, peer: Peer) {
        self.known.insert(peer);
    }

    /// Use exactly these peers from now on; forgotten ones stop being due.
    pub fn set_peers(&mut self, peers: &[Peer]) {
        self.known = peers.iter().copied().collect();
        let known = &self.known;
        self.wants.retain(|peer, _| known.contains(peer));
    }

    pub fn known(&self) -> &BTreeSet<Peer> {
        &self.known
    }

    /// A peer announced these, and we lack them.
    pub fn announced(&mut self, peer: Peer, missing: &[Id], now: Instant) {
        if missing.is_empty() || self.is_blocked(&peer, now) {
            return;
        }
        self.known.insert(peer);
        let want = self.wants.entry(peer).or_default();
        want.ids.extend(missing);
        want.tries = 0;
    }

    /// Time for a plain re-sync with everyone we know.
    pub fn resync_all(&mut self) {
        for peer in &self.known {
            self.wants.entry(*peer).or_default();
        }
    }

    /// Peers to sync with now. Each is marked busy until `finished`.
    pub fn due(&mut self, now: Instant) -> Vec<Peer> {
        let ready: Vec<Peer> = self
            .wants
            .keys()
            .filter(|peer| !self.busy.contains(*peer) && !self.is_blocked(peer, now))
            .filter(|peer| self.cooled_down(peer, now))
            .copied()
            .collect();
        for peer in &ready {
            self.busy.insert(*peer);
            self.last.insert(*peer, now);
        }
        ready
    }

    /// A sync ended. `still_missing` is what of the peer's announces we
    /// still lack; `misbehaved` blocks the peer for a while.
    pub fn finished(
        &mut self,
        peer: Peer,
        still_missing: &BTreeSet<Id>,
        misbehaved: bool,
        now: Instant,
    ) {
        self.busy.remove(&peer);
        if misbehaved {
            self.blocked.insert(peer, now + self.limits.block_for);
            self.wants.remove(&peer);
            return;
        }
        let Some(mut want) = self.wants.remove(&peer) else {
            return;
        };
        want.ids.retain(|id| still_missing.contains(id));
        want.tries += 1;
        if !want.ids.is_empty() && want.tries < MAX_TRIES {
            self.wants.insert(peer, want);
        }
    }

    /// What this peer announced that we still wait for.
    pub fn waiting_on(&self, peer: &Peer) -> Vec<Id> {
        self.wants
            .get(peer)
            .map(|want| want.ids.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn is_blocked(&self, peer: &Peer, now: Instant) -> bool {
        self.blocked.get(peer).is_some_and(|until| now < *until)
    }

    fn cooled_down(&self, peer: &Peer, now: Instant) -> bool {
        self.last
            .get(peer)
            .is_none_or(|last| now.duration_since(*last) >= self.limits.cooldown)
    }
}
