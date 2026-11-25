//! Mods, stepping down, and removing members (SPEC §6.2, §6.9). Core
//! decides who may; these only sign. Admin changes take a quorum and live
//! elsewhere.

use journal_core::Id;
use journal_core::journal::{JournalFacts, ReasonCode, Role, Sweep};

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

/// An admin makes a member a mod.
pub fn grant_mod(writer: &mut Writer<'_>, target: &Id) -> Result<Id, DaemonError> {
    let facts = JournalFacts::RoleGrant {
        target: *target,
        role: Role::Mod,
        quorum: None,
    };
    write_as(writer, &facts, None)
}

/// An admin takes a mod's role away, with a reason.
pub fn remove_mod(
    writer: &mut Writer<'_>,
    target: &Id,
    reason: ReasonCode,
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::RoleRevoke {
        target: *target,
        role: Role::Mod,
        reason: Some(reason),
        quorum: None,
    };
    write_as(writer, &facts, None)
}

/// Give up your own role. Anyone may, alone and with no reason.
pub fn step_down(writer: &mut Writer<'_>, role: Role) -> Result<Id, DaemonError> {
    let facts = JournalFacts::RoleRevoke {
        target: writer.author,
        role,
        reason: None,
        quorum: None,
    };
    write_as(writer, &facts, None)
}

/// Remove a member. `sweep` hides or prunes all they wrote; `branch` also
/// removes everyone who came in through their invites (SPEC §6.2).
pub fn revoke_member(
    writer: &mut Writer<'_>,
    target: &Id,
    reason: ReasonCode,
    sweep: Sweep,
    branch: bool,
) -> Result<Id, DaemonError> {
    let facts = JournalFacts::MemberRevoke {
        target: *target,
        reason,
        sweep,
        branch,
    };
    write_as(writer, &facts, None)
}
