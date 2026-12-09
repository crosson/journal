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

/// Why a node was blocked without us asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It sent data that breaks the rules.
    BadData,
    /// It opened more sessions at once than we allow one node.
    TooManySessions,
}

/// A block that runs out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub until: Instant,
    pub why: Why,
}

/// Cheap to clone; all clones share one list.
#[derive(Debug, Clone)]
pub struct Blocks(Arc<Mutex<Inner>>);

#[derive(Debug)]
struct Inner {
    /// Remember at most this many nodes.
    room: usize,
    until: BTreeMap<Node, Block>,
    /// How many times each node has misbehaved since the app started.
    strikes: BTreeMap<Node, u32>,
    /// Blocked by hand, until unblocked by hand.
    by_hand: BTreeSet<Node>,
    /// Peers that turned us away, and when they last did.
    blocked_us: BTreeMap<Node, Instant>,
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
            blocked_us: BTreeMap::new(),
        })))
    }

    /// This node broke the rules: block it, longer each time.
    pub fn misbehaved(&self, node: Node, now: Instant) {
        self.strike(node, Why::BadData, now);
    }

    /// This node opened too many sessions at once.
    pub fn flooded(&self, node: Node, now: Instant) {
        self.strike(node, Why::TooManySessions, now);
    }

    fn strike(&self, node: Node, why: Why, now: Instant) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        // Sessions already running when the block began don't add strikes.
        if inner
            .until
            .get(&node)
            .is_some_and(|block| block.until > now)
        {
            return;
        }
        // Node IDs cost nothing, so forget old ones before memory fills.
        let Inner {
            room,
            until,
            strikes,
            ..
        } = &mut *inner;
        until.retain(|_, block| block.until > now);
        if strikes.len() >= *room {
            strikes.retain(|node, _| until.contains_key(node));
        }
        if strikes.len() >= *room {
            forget_soonest(until, strikes);
        }
        let strikes = inner.strikes.entry(node).or_insert(0);
        *strikes = strikes.saturating_add(1);
        let wait = wait_after(*strikes, FIRST_BLOCK, LONGEST_BLOCK);
        let until = now + wait;
        inner.until.insert(node, Block { until, why });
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
        Some(self.0.lock().ok()?.until.get(node)?.until)
    }

    /// This peer turned us away: it blocked us.
    pub fn turned_us_away(&self, node: Node, now: Instant) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        if inner.blocked_us.len() >= inner.room {
            // Old news would fill the list for good and hide new blocks.
            inner
                .blocked_us
                .retain(|_, at| now.saturating_duration_since(*at) < LONGEST_BLOCK);
        }
        if inner.blocked_us.len() < inner.room || inner.blocked_us.contains_key(&node) {
            inner.blocked_us.insert(node, now);
        }
    }

    /// This peer answered us, so it no longer blocks us.
    pub fn answered(&self, node: &Node) {
        if let Ok(mut inner) = self.0.lock() {
            inner.blocked_us.remove(node);
        }
    }

    /// Did this peer turn us away lately? No block lasts past a day, so
    /// older news is dropped even if we never reach the peer again.
    pub fn blocks_us(&self, node: &Node, now: Instant) -> bool {
        let Ok(inner) = self.0.lock() else {
            return false;
        };
        inner
            .blocked_us
            .get(node)
            .is_some_and(|at| now.saturating_duration_since(*at) < LONGEST_BLOCK)
    }

    /// Blocks made without us asking that have not run out yet.
    pub fn automatic(&self, now: Instant) -> Vec<(Node, Block)> {
        let Ok(inner) = self.0.lock() else {
            return Vec::new();
        };
        inner
            .until
            .iter()
            .filter(|(_, block)| block.until > now)
            .map(|(node, block)| (*node, *block))
            .collect()
    }
}

impl Default for Blocks {
    fn default() -> Blocks {
        Blocks::new()
    }
}

/// Drop the node whose block ends first.
fn forget_soonest(until: &mut BTreeMap<Node, Block>, strikes: &mut BTreeMap<Node, u32>) {
    let soonest = until
        .iter()
        .min_by_key(|(_, block)| block.until)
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
    fn one_bad_moment_is_one_strike() {
        let blocks = Blocks::new();
        let now = Instant::now();
        for _ in 0..5 {
            blocks.misbehaved(BOB, now);
        }
        assert!(!blocks.is_blocked(&BOB, now + HOUR));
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
    fn each_block_says_why() {
        let blocks = Blocks::new();
        let now = Instant::now();
        blocks.misbehaved(BOB, now);
        blocks.flooded(CAROL, now);
        let found = blocks.automatic(now);
        let whys: Vec<(Node, Why)> = found.iter().map(|(n, b)| (*n, b.why)).collect();
        assert_eq!(whys, [(BOB, Why::BadData), (CAROL, Why::TooManySessions)]);
        assert!(blocks.automatic(now + LONGEST_BLOCK).is_empty());
    }

    #[test]
    fn a_peer_that_answers_no_longer_blocks_us() {
        let blocks = Blocks::new();
        let now = Instant::now();
        blocks.turned_us_away(BOB, now);
        assert!(blocks.blocks_us(&BOB, now));
        assert!(!blocks.blocks_us(&CAROL, now));
        assert!(!blocks.blocks_us(&BOB, now + LONGEST_BLOCK), "old news");
        blocks.answered(&BOB);
        assert!(!blocks.blocks_us(&BOB, now));
    }

    #[test]
    fn old_news_makes_room_for_new() {
        let blocks = Blocks::with_room(1);
        let now = Instant::now();
        blocks.turned_us_away(BOB, now);
        let later = now + LONGEST_BLOCK;
        blocks.turned_us_away(CAROL, later);
        assert!(blocks.blocks_us(&CAROL, later));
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
