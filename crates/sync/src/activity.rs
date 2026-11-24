//! What sync is doing for one journal, so the app can show it.

use std::time::Instant;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    /// Syncs with peers running right now, both ways.
    pub running: usize,
    /// When a sync last ended well.
    pub last_synced: Option<Instant>,
}

impl Activity {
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
    fn an_extra_ending_never_goes_below_zero() {
        let mut activity = Activity::default();
        activity.ended(false, Instant::now());
        assert_eq!(activity.running, 0);
    }
}
