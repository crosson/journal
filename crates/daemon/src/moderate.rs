//! Mod actions the app offers (SPEC §6.2): approve, hide, pin, lock, and
//! undoing them. Core decides who may do each; these only sign the entries.

use journal_core::Id;
use journal_core::journal::{JournalFacts, ReasonCode};

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

/// Let a held post or comment show, or let a member off probation at once
/// (SPEC §6.4).
pub fn approve(writer: &mut Writer<'_>, target: &Id) -> Result<Id, DaemonError> {
    write_as(writer, &JournalFacts::ModApprove { target: *target }, None)
}

/// Hide a post or comment. Its words stay one click away (SPEC §9.5).
pub fn hide(writer: &mut Writer<'_>, target: &Id, reason: ReasonCode) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ModHide {
        target: *target,
        hidden: true,
        reason: Some(reason),
    };
    write_as(writer, &facts, None)
}

pub fn unhide(writer: &mut Writer<'_>, target: &Id) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ModHide {
        target: *target,
        hidden: false,
        reason: None,
    };
    write_as(writer, &facts, None)
}

/// Pin a post to the top of its topic, or unpin it with None.
pub fn pin(
    writer: &mut Writer<'_>,
    post: &Id,
    reason: Option<ReasonCode>,
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ModPin {
        post: *post,
        position: reason.map(|_| 1),
        reason,
    };
    write_as(writer, &facts, None)
}

/// Lock a post so it takes no new comments, or unlock it with None.
pub fn lock(
    writer: &mut Writer<'_>,
    post: &Id,
    reason: Option<ReasonCode>,
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::ModLock {
        post: *post,
        locked: reason.is_some(),
        reason,
    };
    write_as(writer, &facts, None)
}
