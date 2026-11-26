//! Starting a journal's next volume (SPEC §7.2, §7.3). The daemon does the
//! work; the app does it the same way.

use journal_daemon::Home;
use journal_daemon::journals::{self, OpenJournal};
use journal_daemon::sign::now_ms;
use journal_daemon::successor::start_successor;

use crate::error::CliError;

/// Start `which`'s successor, named `name`, carrying posts active in the
/// last `months` months. Only an admin may; the admins come along as is.
pub fn successor(
    home: &Home,
    which: &str,
    name: &str,
    months: u16,
) -> Result<OpenJournal, CliError> {
    let OpenJournal {
        store: old,
        me,
        identities,
    } = journals::open(home, which)?;
    let store = start_successor(home, &old, &me, &identities, name, months, now_ms())?;
    Ok(OpenJournal {
        store,
        me,
        identities,
    })
}
