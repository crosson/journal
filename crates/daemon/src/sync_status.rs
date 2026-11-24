//! What the status bar says about syncing the open journal.

use std::time::{Duration, Instant};

use journal_sync::activity::Activity;
use serde::Serialize;

/// With no good sync for this long, we call it offline.
pub const OFFLINE_AFTER: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncStatus {
    /// The sync node is still starting.
    Opening,
    /// The sync node could not start. Reading and writing still work.
    Off,
    /// A sync with a peer is running now.
    Syncing,
    /// We just started and haven't reached anyone yet.
    Connecting,
    /// A sync worked lately.
    UpToDate { peers: usize, synced_ms_ago: u64 },
    /// We know peers, but none answered lately.
    Offline,
    /// We know no peers for this journal.
    Alone,
}

/// Decide the status from what sync noted. `started` is when the node
/// started serving.
pub fn sync_status(
    activity: &Activity,
    peers: usize,
    started: Instant,
    now: Instant,
) -> SyncStatus {
    if activity.running > 0 {
        return SyncStatus::Syncing;
    }
    if let Some(synced) = activity.last_synced {
        let gap = now.saturating_duration_since(synced);
        if gap < OFFLINE_AFTER {
            return SyncStatus::UpToDate {
                peers,
                synced_ms_ago: u64::try_from(gap.as_millis()).unwrap_or(u64::MAX),
            };
        }
    }
    if peers == 0 {
        return SyncStatus::Alone;
    }
    if now.saturating_duration_since(started) < OFFLINE_AFTER {
        return SyncStatus::Connecting;
    }
    SyncStatus::Offline
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_running_sync_wins() {
        let start = Instant::now();
        let activity = Activity {
            running: 1,
            last_synced: None,
        };
        assert_eq!(
            sync_status(&activity, 0, start, later(start, 999)),
            SyncStatus::Syncing
        );
    }

    #[test]
    fn a_recent_sync_is_up_to_date() {
        let start = Instant::now();
        let activity = Activity {
            running: 0,
            last_synced: Some(later(start, 10)),
        };
        assert_eq!(
            sync_status(&activity, 2, start, later(start, 70)),
            SyncStatus::UpToDate {
                peers: 2,
                synced_ms_ago: 60_000
            }
        );
    }

    #[test]
    fn an_old_sync_is_offline() {
        let start = Instant::now();
        let activity = Activity {
            running: 0,
            last_synced: Some(start),
        };
        assert_eq!(
            sync_status(&activity, 2, start, later(start, 5 * 60)),
            SyncStatus::Offline
        );
    }

    #[test]
    fn no_peers_is_alone() {
        let start = Instant::now();
        assert_eq!(
            sync_status(&Activity::default(), 0, start, start),
            SyncStatus::Alone
        );
    }

    #[test]
    fn early_on_we_are_still_connecting() {
        let start = Instant::now();
        let quiet = Activity::default();
        assert_eq!(
            sync_status(&quiet, 3, start, later(start, 60)),
            SyncStatus::Connecting
        );
        assert_eq!(
            sync_status(&quiet, 3, start, later(start, 5 * 60)),
            SyncStatus::Offline
        );
    }

    #[test]
    fn shows_as_json_the_page_can_read() {
        let up = SyncStatus::UpToDate {
            peers: 1,
            synced_ms_ago: 5,
        };
        assert_eq!(
            serde_json::to_string(&up).ok().as_deref(),
            Some(r#"{"state":"up_to_date","peers":1,"synced_ms_ago":5}"#)
        );
        assert_eq!(
            serde_json::to_string(&SyncStatus::Offline).ok().as_deref(),
            Some(r#"{"state":"offline"}"#)
        );
    }
}
