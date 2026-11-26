//! What sync is doing for one journal, so the app can show it.

use std::collections::VecDeque;
use std::time::Instant;

use crate::live::Peer;

/// How many finished syncs are kept for `serve` to print.
const KEEP_DONE: usize = 32;

/// One sync that ended well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncDone {
    /// Counts up from 1 for each one, so a reader knows which are new.
    pub number: u64,
    pub peer: Peer,
    /// Entries placed during it.
    pub new_entries: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// Syncs with peers running right now, both ways.
    pub running: usize,
    /// When a sync last ended well.
    pub last_synced: Option<Instant>,
    /// The last few syncs that ended well, oldest first.
    done: VecDeque<SyncDone>,
    numbered: u64,
}

impl Activity {
    /// A sync with `peer` ended well, placing `new_entries`.
    pub fn record(&mut self, peer: Peer, new_entries: usize) {
        self.numbered += 1;
        self.done.push_back(SyncDone {
            number: self.numbered,
            peer,
            new_entries,
        });
        if self.done.len() > KEEP_DONE {
            self.done.pop_front();
        }
    }

    /// Finished syncs numbered after `seen`.
    pub fn done_after(&self, seen: u64) -> Vec<SyncDone> {
        self.done
            .iter()
            .filter(|d| d.number > seen)
            .copied()
            .collect()
    }

    pub fn began(&mut self) {
        self.running = self.running.saturating_add(1);
    }

    pub fn ended(&mut self, worked: bool, now: Instant) {
        self.running = self.running.saturating_sub(1);
        if worked {
            self.last_synced = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_running_syncs() {
        let mut activity = Activity::default();
        activity.began();
        activity.began();
        assert_eq!(activity.running, 2);
        activity.ended(true, Instant::now());
        assert_eq!(activity.running, 1);
    }

    #[test]
    fn only_a_good_ending_counts_as_synced() {
        let mut activity = Activity::default();
        activity.began();
        activity.ended(false, Instant::now());
        assert_eq!(activity.last_synced, None);
        let now = Instant::now();
        activity.began();
        activity.ended(true, now);
        assert_eq!(activity.last_synced, Some(now));
    }

    #[test]
    fn finished_syncs_are_numbered_and_only_the_last_few_kept() {
        let mut activity = Activity::default();
        for n in 0..40 {
            activity.record([1; 32], n);
        }
        let all = activity.done_after(0);
        assert_eq!(all.len(), KEEP_DONE);
        assert_eq!(
            all.last().map(|d| (d.number, d.new_entries)),
            Some((40, 39))
        );
        assert_eq!(activity.done_after(38).len(), 2);
        assert!(activity.done_after(40).is_empty());
    }

    #[test]
    fn an_extra_ending_never_goes_below_zero() {
        let mut activity = Activity::default();
        activity.ended(false, Instant::now());
        assert_eq!(activity.running, 0);
    }
}
