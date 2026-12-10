//! Who to sync with next, and when. Plain logic with times passed in, so
//! the limits are easy to test.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use journal_core::Id;

use super::scores::{Scores, pick};
use crate::blocks::Blocks;
use crate::wire::NODE_ID_LEN;

/// A peer, by iroh node ID.
pub type Peer = [u8; NODE_ID_LEN];

/// Tries per announce: the peer that passed it on may still be fetching it.
pub const MAX_TRIES: u8 = 3;

/// The wait after this many misses in a row: `first`, then twice as long
/// each time, never more than `longest`.
pub fn wait_after(misses: u32, first: Duration, longest: Duration) -> Duration {
    let doublings = misses.saturating_sub(1).min(16);
    first.saturating_mul(1 << doublings).min(longest)
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Gap between two syncs with one peer.
    pub cooldown: Duration,
    /// The wait after one miss. Each miss in a row doubles it.
    pub retry_after: Duration,
    /// The longest wait between tries of a peer we can't reach.
    pub max_wait: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            cooldown: Duration::from_secs(10),
            retry_after: Duration::from_secs(2 * 60),
            max_wait: Duration::from_secs(60 * 60),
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
    /// Shared with every journal's schedule.
    blocks: Blocks,
    /// Peers we couldn't reach, and when to try them next.
    backoff: BTreeMap<Peer, Instant>,
    /// How often each known peer was up to date lately.
    scores: Scores,
}

impl Schedule {
    pub fn new(limits: Limits, blocks: Blocks) -> Schedule {
        Schedule {
            limits,
            blocks,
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
        self.scores.keep_only(&self.known);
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

    /// A plain re-sync with everyone we know: at startup, or when asked.
    pub fn resync_all(&mut self) {
        for peer in &self.known {
            self.wants.entry(*peer).or_default();
        }
    }

    /// The timer's re-sync (SPEC §14.2): the best peer and 2 at random,
    /// plus any peer we missed whose wait before the next try is over.
    /// `seed` drives the random part.
    pub fn resync_some(&mut self, now: Instant, seed: u64) {
        let ready: Vec<Peer> = self
            .known
            .iter()
            .filter(|peer| !self.is_blocked(peer, now) && !self.backing_off(peer, now))
            .copied()
            .collect();
        let (retry, normal): (Vec<Peer>, Vec<Peer>) = ready
            .into_iter()
            .partition(|peer| self.backoff.contains_key(peer));
        for peer in pick(&normal, &self.scores, seed).into_iter().chain(retry) {
            self.wants.entry(peer).or_default();
        }
    }

    /// After a sync we started: was the peer up to date? Couldn't reach
    /// it counts as no.
    pub fn scored(&mut self, peer: Peer, up_to_date: bool) {
        self.scores.note(peer, up_to_date);
    }

    /// A peer's score, from 0 to `scores::TOP`.
    pub fn score(&self, peer: &Peer) -> u32 {
        self.scores.of(peer)
    }

    /// Peers to sync with now. Each is marked busy until `finished`.
    pub fn due(&mut self, now: Instant) -> Vec<Peer> {
        let ready: Vec<Peer> = self
            .wants
            .keys()
            .filter(|peer| !self.busy.contains(*peer) && !self.is_blocked(peer, now))
            .filter(|peer| self.cooled_down(peer, now) && !self.backing_off(peer, now))
            .copied()
            .collect();
        for peer in &ready {
            self.busy.insert(*peer);
            self.last.insert(*peer, now);
        }
        ready
    }

    /// A sync ended. `still_missing` is what of the peer's announces we
    /// still lack; `misbehaved` blocks the peer everywhere for a while.
    pub fn finished(
        &mut self,
        peer: Peer,
        still_missing: &BTreeSet<Id>,
        misbehaved: bool,
        now: Instant,
    ) {
        self.busy.remove(&peer);
        if misbehaved {
            self.blocks.misbehaved(peer, now);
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

    /// We couldn't reach this peer `misses` times in a row: wait before the
    /// next try, twice as long each time, up to `max_wait` (SPEC §14.2).
    pub fn missed(&mut self, peer: Peer, misses: u8, now: Instant) {
        let wait = wait_after(
            u32::from(misses),
            self.limits.retry_after,
            self.limits.max_wait,
        );
        self.backoff.insert(peer, now + wait);
    }

    /// We reached this peer: no more waiting.
    pub fn reached(&mut self, peer: &Peer) {
        self.backoff.remove(peer);
        self.blocks.answered(peer);
    }

    /// This peer closed on us because it blocked us.
    pub fn blocked_us(&self, peer: Peer, now: Instant) {
        self.blocks.turned_us_away(peer, now);
    }

    /// When we will try this peer next, if we are waiting on it.
    pub fn next_try(&self, peer: &Peer) -> Option<Instant> {
        self.backoff.get(peer).copied()
    }

    fn backing_off(&self, peer: &Peer, now: Instant) -> bool {
        self.backoff.get(peer).is_some_and(|until| now < *until)
    }

    /// What this peer announced that we still wait for.
    pub fn waiting_on(&self, peer: &Peer) -> Vec<Id> {
        self.wants
            .get(peer)
            .map(|want| want.ids.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn is_blocked(&self, peer: &Peer, now: Instant) -> bool {
        self.blocks.is_blocked(peer, now)
    }

    fn cooled_down(&self, peer: &Peer, now: Instant) -> bool {
        self.last
            .get(peer)
            .is_none_or(|last| now.duration_since(*last) >= self.limits.cooldown)
    }
}
