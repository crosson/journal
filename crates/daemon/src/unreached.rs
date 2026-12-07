//! Journals we were asked to follow but could not fetch yet. Each is tried
//! again later, with a longer wait after each miss, and never given up on:
//! the peer may be a laptop that is asleep.

use std::time::{Duration, Instant};

use journal_core::Id;
use journal_sync::live::wait_after;

use crate::links::Link;
use crate::peer::Via;

pub const FIRST_WAIT: Duration = Duration::from_secs(5);
pub const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);

/// One journal not reached yet.
#[derive(Debug, Clone)]
pub struct Unreached {
    pub link: Link,
    pub via: Option<Via>,
    /// Why the last try failed.
    pub why: String,
    misses: u32,
    next_try: Instant,
}

impl Unreached {
    pub fn journal(&self) -> Id {
        self.link.journal
    }
}

/// The list of journals not reached yet.
#[derive(Debug, Default)]
pub struct UnreachedList {
    list: Vec<Unreached>,
}

impl UnreachedList {
    pub fn all(&self) -> &[Unreached] {
        &self.list
    }

    /// A try failed. The next waits longer than the last.
    pub fn missed(&mut self, link: &Link, via: Option<Via>, why: String, now: Instant) {
        let at = self.list.iter().position(|u| u.journal() == link.journal);
        let misses = at.map_or(0, |at| self.list[at].misses) + 1;
        let next = Unreached {
            link: link.clone(),
            via,
            why,
            misses,
            next_try: now + wait_after(misses, FIRST_WAIT, LONGEST_WAIT),
        };
        match at {
            Some(at) => self.list[at] = next,
            None => self.list.push(next),
        }
    }

    /// Reached at last, or no longer wanted.
    pub fn remove(&mut self, journal: &Id) {
        self.list.retain(|u| u.journal() != *journal);
    }

    /// The ones whose wait is over.
    pub fn due(&self, now: Instant) -> Vec<Unreached> {
        self.list
            .iter()
            .filter(|u| u.next_try <= now)
            .cloned()
            .collect()
    }
}
