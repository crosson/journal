//! Nodes we ignore, shared by every journal (SPEC §15.4). Blocks for
//! misbehaving are kept in memory only, so they end when the app closes.
//! Blocks by hand are saved by the daemon and given here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::live::wait_after;
use crate::wire::NODE_ID_LEN;

type Node = [u8; NODE_ID_LEN];

/// The first block lasts this long; each next one twice as long.
pub const FIRST_BLOCK: Duration = Duration::from_secs(60 * 60);
/// No block lasts longer than this.
pub const LONGEST_BLOCK: Duration = Duration::from_secs(24 * 60 * 60);
/// Strikes and blocks kept for at most this many nodes, by default.
pub const MOST_REMEMBERED: usize = 4096;

/// Cheap to clone; all clones share one list.
#[derive(Debug, Clone)]
pub struct Blocks(Arc<Mutex<Inner>>);

#[derive(Debug)]
struct Inner {
    /// Remember at most this many nodes.
    room: usize,
    until: BTreeMap<Node, Instant>,
    /// How many times each node has misbehaved since the app started.
    strikes: BTreeMap<Node, u32>,
    /// Blocked by hand, until unblocked by hand.
    by_hand: BTreeSet<Node>,
}

impl Blocks {
    pub fn new() -> Blocks {
        Blocks::with_room(MOST_REMEMBERED)
    }

    /// A list that remembers at most `room` nodes.
    pub fn with_room(room: usize) -> Blocks {
        Blocks(Arc::new(Mutex::new(Inner {
            room,
            until: BTreeMap::new(),
            strikes: BTreeMap::new(),
            by_hand: BTreeSet::new(),
        })))
    }

    /// This node broke the rules: block it, longer each time.
    pub fn misbehaved(&self, node: Node, now: Instant) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        // Node IDs cost nothing, so forget old ones before memory fills.
        let Inner {
            room,
            until,
            strikes,
            ..
        } = &mut *inner;
        until.retain(|_, until| *until > now);
        if strikes.len() >= *room {
            strikes.retain(|node, _| until.contains_key(node));
        }
        if strikes.len() >= *room {
            forget_soonest(until, strikes);
        }
        let strikes = inner.strikes.entry(node).or_insert(0);
        *strikes = strikes.saturating_add(1);
        let wait = wait_after(*strikes, FIRST_BLOCK, LONGEST_BLOCK);
        inner.until.insert(node, now + wait);
    }

    pub fn is_blocked(&self, node: &Node, now: Instant) -> bool {
        self.is_blocked_by_hand(node) || self.blocked_until(node).is_some_and(|until| now < until)
    }

    /// Use exactly these blocks by hand from now on.
    pub fn set_by_hand(&self, nodes: BTreeSet<Node>) {
        if let Ok(mut inner) = self.0.lock() {
            inner.by_hand = nodes;
        }
    }

    pub fn is_blocked_by_hand(&self, node: &Node) -> bool {
        self.0
            .lock()
            .is_ok_and(|inner| inner.by_hand.contains(node))
    }

    /// When this node's block ends, if it has one.
    pub fn blocked_until(&self, node: &Node) -> Option<Instant> {
        self.0.lock().ok()?.until.get(node).copied()
    }
}

impl Default for Blocks {
    fn default() -> Blocks {
        Blocks::new()
    }
}

/// Drop the node whose block ends first.
fn forget_soonest(until: &mut BTreeMap<Node, Instant>, strikes: &mut BTreeMap<Node, u32>) {
    let soonest = until
        .iter()
        .min_by_key(|(_, end)| **end)
        .map(|(node, _)| *node);
    if let Some(node) = soonest {
        until.remove(&node);
        strikes.remove(&node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOB: Node = [2; 32];
    const CAROL: Node = [3; 32];
    const HOUR: Duration = Duration::from_secs(60 * 60);
    const ROOM: usize = 64;

    #[test]
    fn each_block_lasts_longer_up_to_a_day() {
        let blocks = Blocks::new();
        let mut now = Instant::now();
        for hours in [1, 2, 4, 8, 16, 24, 24] {
            blocks.misbehaved(BOB, now);
            let wait = HOUR * hours;
            assert!(blocks.is_blocked(&BOB, now + wait - Duration::from_secs(1)));
            assert!(!blocks.is_blocked(&BOB, now + wait), "{hours} hours");
            now += wait;
        }
        assert!(!blocks.is_blocked(&CAROL, now));
    }

    #[test]
    fn blocks_by_hand_never_run_out() {
        let blocks = Blocks::new();
        let now = Instant::now();
        blocks.set_by_hand(BTreeSet::from([BOB]));
        assert!(blocks.is_blocked(&BOB, now + LONGEST_BLOCK * 365));
        assert!(!blocks.is_blocked(&CAROL, now));
        blocks.set_by_hand(BTreeSet::new());
        assert!(!blocks.is_blocked(&BOB, now));
    }

    #[test]
    fn many_new_nodes_do_not_fill_memory() {
        let blocks = Blocks::with_room(ROOM);
        let mut now = Instant::now();
        for n in 0..(ROOM as u32 * 2) {
            let mut node = [0; 32];
            node[..4].copy_from_slice(&n.to_be_bytes());
            blocks.misbehaved(node, now);
            now += LONGEST_BLOCK;
        }
        let Ok(inner) = blocks.0.lock() else {
            panic!("poisoned");
        };
        assert!(inner.strikes.len() <= ROOM);
        assert!(inner.until.len() <= 1);
    }

    #[test]
    fn many_new_nodes_at_once_do_not_fill_memory() {
        let blocks = Blocks::with_room(ROOM);
        let now = Instant::now();
        for n in 0..(ROOM as u32 * 2) {
            let mut node = [0; 32];
            node[..4].copy_from_slice(&n.to_be_bytes());
            blocks.misbehaved(node, now);
        }
        let Ok(inner) = blocks.0.lock() else {
            panic!("poisoned");
        };
        assert!(inner.strikes.len() <= ROOM);
        assert!(inner.until.len() <= ROOM);
    }

    #[test]
    fn clones_share_one_list() {
        let blocks = Blocks::new();
        let other = blocks.clone();
        let now = Instant::now();
        other.misbehaved(BOB, now);
        assert!(blocks.is_blocked(&BOB, now));
    }
}
