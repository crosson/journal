//! Nodes we ignore for misbehaving, shared by every journal (SPEC §15.4).
//! Kept in memory only: blocks end when the app closes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::live::wait_after;
use crate::wire::NODE_ID_LEN;

type Node = [u8; NODE_ID_LEN];

/// The first block lasts this long; each next one twice as long.
pub const FIRST_BLOCK: Duration = Duration::from_secs(60 * 60);
/// No block lasts longer than this.
pub const LONGEST_BLOCK: Duration = Duration::from_secs(24 * 60 * 60);

/// Cheap to clone; all clones share one list.
#[derive(Debug, Clone, Default)]
pub struct Blocks(Arc<Mutex<Inner>>);

#[derive(Debug, Default)]
struct Inner {
    until: BTreeMap<Node, Instant>,
    /// How many times each node has misbehaved since the app started.
    strikes: BTreeMap<Node, u32>,
}

impl Blocks {
    pub fn new() -> Blocks {
        Blocks::default()
    }

    /// This node broke the rules: block it, longer each time.
    pub fn misbehaved(&self, node: Node, now: Instant) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        let strikes = inner.strikes.entry(node).or_insert(0);
        *strikes = strikes.saturating_add(1);
        let wait = wait_after(*strikes, FIRST_BLOCK, LONGEST_BLOCK);
        inner.until.insert(node, now + wait);
    }

    pub fn is_blocked(&self, node: &Node, now: Instant) -> bool {
        self.blocked_until(node).is_some_and(|until| now < until)
    }

    /// When this node's block ends, if it has one.
    pub fn blocked_until(&self, node: &Node) -> Option<Instant> {
        self.0.lock().ok()?.until.get(node).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOB: Node = [2; 32];
    const CAROL: Node = [3; 32];
    const HOUR: Duration = Duration::from_secs(60 * 60);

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
    fn clones_share_one_list() {
        let blocks = Blocks::new();
        let other = blocks.clone();
        let now = Instant::now();
        other.misbehaved(BOB, now);
        assert!(blocks.is_blocked(&BOB, now));
    }
}
