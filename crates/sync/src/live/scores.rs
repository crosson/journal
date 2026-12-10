//! Which peers to re-sync with (SPEC §14.2, re-sync): the one with the
//! best score, and a few picked at random. A score says how often a peer
//! was up to date lately; it is not a judgment of the peer.

use std::collections::{BTreeMap, BTreeSet};

use super::schedule::Peer;

/// Peers to re-sync with each time: the best one and the rest at random.
pub const RESYNC_PEERS: usize = 3;

/// A full score. Whole numbers, so tests can check them exactly.
pub const TOP: u32 = 1024;
/// Where a new peer starts: half.
pub const START: u32 = TOP / 2;

/// Each peer's score, for the peers we know.
#[derive(Debug, Default)]
pub struct Scores {
    by_peer: BTreeMap<Peer, u32>,
}

impl Scores {
    pub fn of(&self, peer: &Peer) -> u32 {
        self.by_peer.get(peer).copied().unwrap_or(START)
    }

    /// After a sync: move a quarter of the way toward full if the peer was
    /// up to date, or toward nothing if not.
    pub fn note(&mut self, peer: Peer, up_to_date: bool) {
        let now = self.of(&peer);
        let goal = if up_to_date { TOP } else { 0 };
        let next = now - now / 4 + goal / 4;
        self.by_peer.insert(peer, next);
    }

    /// Keep scores only for these peers, so there are never more scores
    /// than known peers.
    pub fn keep_only(&mut self, known: &BTreeSet<Peer>) {
        self.by_peer.retain(|peer, _| known.contains(peer));
    }
}

/// Pick who to re-sync with from these peers: the best score, then the
/// rest at random. `seed` drives the random part, so tests can repeat it.
pub fn pick(peers: &[Peer], scores: &Scores, seed: u64) -> Vec<Peer> {
    if peers.len() <= RESYNC_PEERS {
        return peers.to_vec();
    }
    let mut order = peers.to_vec();
    shuffle(&mut order, seed);
    // After the shuffle, the first best one wins, so ties go at random.
    let mut best = 0;
    for (i, peer) in order.iter().enumerate() {
        if scores.of(peer) > scores.of(&order[best]) {
            best = i;
        }
    }
    let first = order.remove(best);
    let mut picked = vec![first];
    picked.extend(order.into_iter().take(RESYNC_PEERS - 1));
    picked
}

/// A plain shuffle with a small number maker. Not for secrets.
fn shuffle(list: &mut [Peer], seed: u64) {
    let mut state = seed | 1;
    for i in (1..list.len()).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let j = ((state >> 33) % (i as u64 + 1)) as usize;
        list.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(n: u8) -> Peer {
        [n; 32]
    }

    #[test]
    fn a_score_moves_a_quarter_of_the_way() {
        let mut scores = Scores::default();
        assert_eq!(scores.of(&peer(1)), 512);
        scores.note(peer(1), true);
        assert_eq!(scores.of(&peer(1)), 640);
        scores.note(peer(1), false);
        assert_eq!(scores.of(&peer(1)), 480);
        for _ in 0..40 {
            scores.note(peer(1), true);
        }
        assert!(scores.of(&peer(1)) <= TOP, "never above full");
        assert!(scores.of(&peer(1)) > TOP - 8, "close to full");
    }

    #[test]
    fn few_peers_are_all_picked() {
        let peers = [peer(1), peer(2), peer(3)];
        let picked = pick(&peers, &Scores::default(), 7);
        assert_eq!(picked, peers);
    }

    #[test]
    fn the_best_peer_is_always_picked_with_two_others() {
        let peers: Vec<Peer> = (1..=10).map(peer).collect();
        let mut scores = Scores::default();
        scores.note(peer(6), true);
        let mut seen = std::collections::BTreeSet::new();
        for seed in 0..200 {
            let picked = pick(&peers, &scores, seed);
            assert_eq!(picked.len(), 3);
            assert_eq!(picked[0], peer(6), "seed {seed}");
            let mut unique = picked.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), 3, "no repeats, seed {seed}");
            seen.extend(picked);
        }
        assert_eq!(seen.len(), 10, "every peer gets a turn");
    }

    #[test]
    fn scores_go_with_the_peers() {
        let mut scores = Scores::default();
        scores.note(peer(1), true);
        scores.note(peer(2), true);
        scores.keep_only(&[peer(2)].into_iter().collect());
        assert_eq!(scores.of(&peer(1)), START, "forgotten");
        assert_eq!(scores.by_peer.len(), 1);
    }
}
