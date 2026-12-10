//! Changing a journal's knobs (SPEC §13.4). One admin may; core checks
//! the limits. Each change counts only for what comes after it.

use journal_core::Id;
use journal_core::journal::{JournalFacts, KnobChanges};

use crate::error::DaemonError;
use crate::write::{Writer, write_as};

pub fn change_knobs(writer: &mut Writer<'_>, changes: KnobChanges) -> Result<Id, DaemonError> {
    let mut changes = changes;
    set_image_protocol(&mut changes, writer.store.state().current().knobs.protocol);
    if changes.is_empty() {
        return Err(DaemonError::NothingToChange);
    }
    write_as(writer, &JournalFacts::Knobs(changes), None)
}

fn set_image_protocol(changes: &mut KnobChanges, current_protocol: u16) {
    if changes.images.is_some() && current_protocol < 2 {
        changes.protocol = Some(2);
    }
}

#[cfg(test)]
mod tests {
    use super::set_image_protocol;
    use journal_core::journal::{Images, KnobChanges};

    #[test]
    fn enabling_images_on_level_one_sets_protocol_two() {
        let mut changes = KnobChanges {
            images: Some(Images::Click),
            ..KnobChanges::default()
        };
        set_image_protocol(&mut changes, 1);
        assert_eq!(changes.protocol, Some(2));
        assert_eq!(changes.images, Some(Images::Click));
    }

    #[test]
    fn image_changes_do_not_raise_newer_protocols_again() {
        let mut changes = KnobChanges {
            images: Some(Images::Off),
            ..KnobChanges::default()
        };
        set_image_protocol(&mut changes, 2);
        assert_eq!(changes.protocol, None);
    }
}
