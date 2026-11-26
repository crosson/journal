//! Changing a journal's knobs (SPEC §13.4). One admin may; core checks
//! the limits. Each change counts only for what comes after it.

use journal_core::Id;
use journal_core::journal::{JournalFacts, KnobChanges};

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

pub fn change_knobs(writer: &mut Writer<'_>, changes: KnobChanges) -> Result<Id, DaemonError> {
    if changes.is_empty() {
        return Err(DaemonError::NothingToChange);
    }
    write_as(writer, &JournalFacts::Knobs(changes), None)
}
