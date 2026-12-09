//! Numbers a busy seed may want to raise. The defaults suit an app.

use crate::blocks::MOST_REMEMBERED;
use crate::gate::{MOST_SESSIONS, MOST_SESSIONS_EACH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetLimits {
    /// Sessions we answer at once, from all nodes together.
    pub sessions: usize,
    /// Sessions we answer at once for one node.
    pub sessions_each: usize,
    /// Nodes the block list remembers.
    pub remembered: usize,
}

impl Default for NetLimits {
    fn default() -> NetLimits {
        NetLimits {
            sessions: MOST_SESSIONS,
            sessions_each: MOST_SESSIONS_EACH,
            remembered: MOST_REMEMBERED,
        }
    }
}
