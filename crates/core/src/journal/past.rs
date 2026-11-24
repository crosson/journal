//! An entry's causal past: every entry it had seen (SPEC §9), kept small.
//!
//! Each device's entries form a chain: `seq` 0, 1, 2, … each pointing back
//! to the one before (SPEC §9.2). A *lane* is one unbroken run of such a
//! chain. Seeing a lane's entry at position 7 means seeing its positions
//! 0–7 too. So a past is just, for each lane it has seen, the highest
//! position: a "lane clock". Its size depends on how many lanes there are,
//! not how many entries.
//!
//! To save memory, a clock is stored as "my parent's clock, plus a few
//! changes". Every `FLATTEN_AT` steps it is written out in full, so finding
//! a lane never walks far.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// Lanes are numbered as they are made.
pub type Lane = u32;

/// How many "parent plus changes" steps before a clock is written in full.
const FLATTEN_AT: u8 = 32;

/// The entries one entry had seen, not counting itself.
#[derive(Clone)]
pub enum Past {
    /// A lane clock. None means nothing seen yet.
    Clock(Option<Arc<Node>>),
    /// Every accepted entry: the journal as it is now.
    Everything,
}

/// One step of a clock: changes on top of an older clock.
pub struct Node {
    base: Option<Arc<Node>>,
    /// (lane, highest position seen), sorted by lane.
    changes: Vec<(Lane, u64)>,
    depth: u8,
}

impl Past {
    /// Nothing seen yet, like the genesis.
    pub fn nothing() -> Past {
        Past::Clock(None)
    }

    /// The highest position seen in this lane, if any. Everything has seen
    /// every position.
    pub fn lane_position(&self, lane: Lane) -> Option<u64> {
        match self {
            Past::Everything => Some(u64::MAX),
            Past::Clock(node) => node.as_deref().and_then(|n| n.position(lane)),
        }
    }

    /// This past, also having seen these (lane, position) pairs. Positions
    /// that are not higher than what it already saw change nothing.
    pub fn with(&self, seen: &[(Lane, u64)]) -> Past {
        let Past::Clock(node) = self else {
            return Past::Everything;
        };
        let mut changes: Vec<(Lane, u64)> = seen
            .iter()
            .filter(|(lane, at)| self.lane_position(*lane).is_none_or(|old| old < *at))
            .copied()
            .collect();
        if changes.is_empty() {
            return self.clone();
        }
        changes.sort();
        changes.dedup_by(|later, earlier| {
            // Same lane twice: keep the higher position.
            if later.0 == earlier.0 {
                earlier.1 = earlier.1.max(later.1);
                true
            } else {
                false
            }
        });
        let depth = node.as_ref().map_or(0, |n| n.depth + 1);
        let stacked = Node {
            base: node.clone(),
            changes,
            depth,
        };
        if depth < FLATTEN_AT {
            return Past::Clock(Some(Arc::new(stacked)));
        }
        let full: Vec<(Lane, u64)> = stacked.full().into_iter().collect();
        Past::Clock(Some(Arc::new(Node {
            base: None,
            changes: full,
            depth: 0,
        })))
    }

    /// Every (lane, position) this past has seen. Everything returns none:
    /// it is not a list.
    pub fn lanes(&self) -> BTreeMap<Lane, u64> {
        match self {
            Past::Clock(Some(node)) => node.full(),
            _ => BTreeMap::new(),
        }
    }
}

impl Node {
    fn position(&self, lane: Lane) -> Option<u64> {
        let mut node = self;
        loop {
            if let Ok(at) = node.changes.binary_search_by_key(&lane, |(l, _)| *l) {
                return Some(node.changes[at].1);
            }
            node = node.base.as_deref()?;
        }
    }

    fn full(&self) -> BTreeMap<Lane, u64> {
        let mut steps = vec![self];
        while let Some(base) = steps.last().and_then(|n| n.base.as_deref()) {
            steps.push(base);
        }
        let mut full = BTreeMap::new();
        // Oldest first, so newer changes win.
        for step in steps.iter().rev() {
            full.extend(step.changes.iter().copied());
        }
        full
    }
}

impl Default for Past {
    fn default() -> Past {
        Past::nothing()
    }
}

impl PartialEq for Past {
    fn eq(&self, other: &Past) -> bool {
        match (self, other) {
            (Past::Everything, Past::Everything) => true,
            (Past::Clock(_), Past::Clock(_)) => self.lanes() == other.lanes(),
            _ => false,
        }
    }
}

impl Eq for Past {}

impl fmt::Debug for Past {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Past::Everything => f.write_str("Past::Everything"),
            Past::Clock(_) => write!(f, "Past{:?}", self.lanes()),
        }
    }
}
