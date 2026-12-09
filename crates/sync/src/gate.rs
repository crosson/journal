//! How many sessions we answer at once, in all and for one node. Node IDs
//! cost nothing to make, so one node must not take every place (SPEC §15.3).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::wire::NODE_ID_LEN;

/// Sessions we answer at once, from all nodes together.
pub const MOST_SESSIONS: usize = 128;
/// Sessions we answer at once for one node: about one per shared journal.
pub const MOST_SESSIONS_EACH: usize = 16;

type Node = [u8; NODE_ID_LEN];

#[derive(Clone)]
pub struct Gate {
    counts: Arc<Mutex<Counts>>,
    most: usize,
    most_each: usize,
}

#[derive(Default)]
struct Counts {
    total: usize,
    by_node: BTreeMap<Node, usize>,
}

/// One place in the gate. It is given back when dropped.
pub struct Pass {
    counts: Arc<Mutex<Counts>>,
    node: Node,
}

impl Gate {
    pub fn new(most: usize, most_each: usize) -> Gate {
        Gate {
            counts: Arc::default(),
            most,
            most_each,
        }
    }

    /// A place for this node's session, or None if we are full.
    pub fn enter(&self, node: Node) -> Option<Pass> {
        let mut counts = self.counts.lock().ok()?;
        let theirs = counts.by_node.get(&node).copied().unwrap_or(0);
        if counts.total >= self.most || theirs >= self.most_each {
            return None;
        }
        counts.total += 1;
        counts.by_node.insert(node, theirs + 1);
        Some(Pass {
            counts: self.counts.clone(),
            node,
        })
    }
}

impl Default for Gate {
    fn default() -> Gate {
        Gate::new(MOST_SESSIONS, MOST_SESSIONS_EACH)
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let Ok(mut counts) = self.counts.lock() else {
            return;
        };
        counts.total = counts.total.saturating_sub(1);
        if let Some(n) = counts.by_node.get_mut(&self.node) {
            *n -= 1;
            if *n == 0 {
                counts.by_node.remove(&self.node);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_node_cannot_take_every_place() {
        let gate = Gate::new(3, 2);
        let first = gate.enter([1; 32]);
        let second = gate.enter([1; 32]);
        assert!(first.is_some() && second.is_some());
        assert!(gate.enter([1; 32]).is_none());
        let other = gate.enter([2; 32]);
        assert!(other.is_some());
        assert!(gate.enter([3; 32]).is_none());
        drop(first);
        assert!(gate.enter([3; 32]).is_some());
    }

    #[test]
    fn places_come_back() {
        let gate = Gate::new(1, 1);
        for _ in 0..3 {
            let pass = gate.enter([1; 32]);
            assert!(pass.is_some());
            assert!(gate.enter([2; 32]).is_none());
        }
    }
}
