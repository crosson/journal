//! Counts for the journal's info page. Times are claimed, never trusted
//! (SPEC §11), so a time from the future counts as now.

use rusqlite::params;

use super::Index;
use super::query::{as_i64, as_u64};
use crate::error::StoreError;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// Shown posts and comments only: held, hidden, and removed ones don't count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub posts: u64,
    pub comments: u64,
    pub posts_this_week: u64,
    pub posts_this_month: u64,
    /// The newest post or comment, if any.
    pub last_activity: Option<u64>,
}

impl Index {
    pub fn activity(&self, now: u64) -> Result<Activity, StoreError> {
        let conn = self.connection();
        let week = as_i64(now.saturating_sub(7 * DAY_MS));
        let month = as_i64(now.saturating_sub(30 * DAY_MS));
        let now = as_i64(now);
        let (posts, posts_this_week, posts_this_month, last_post): (i64, i64, i64, Option<i64>) =
            conn.query_row(
                "SELECT COUNT(*),
                        COUNT(*) FILTER (WHERE MIN(time, ?1) >= ?2),
                        COUNT(*) FILTER (WHERE MIN(time, ?1) >= ?3),
                        MAX(MIN(time, ?1))
                 FROM posts WHERE status = 'shown'",
                params![now, week, month],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
        let (comments, last_comment): (i64, Option<i64>) = conn.query_row(
            "SELECT COUNT(*), MAX(MIN(time, ?1)) FROM comments WHERE status = 'shown'",
            params![now],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Activity {
            posts: as_u64(posts),
            comments: as_u64(comments),
            posts_this_week: as_u64(posts_this_week),
            posts_this_month: as_u64(posts_this_month),
            last_activity: last_post.max(last_comment).map(as_u64),
        })
    }
}
