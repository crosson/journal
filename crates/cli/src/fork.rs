//! Forking a journal (SPEC §7.1). The daemon does the work.

use journal_daemon::Home;
use journal_daemon::fork::{ForkPlan, fork as fork_journal};
use journal_daemon::journals::{self, OpenJournal};

use crate::error::CliError;

/// Fork `which` at its latest entries, named `name`, with you as its only
/// admin. Knobs are copied; `private` makes the fork private.
pub fn fork(home: &Home, which: &str, name: &str, private: bool) -> Result<OpenJournal, CliError> {
    let OpenJournal {
        store,
        me,
        identities,
    } = journals::open(home, which)?;
    let plan = ForkPlan {
        name: name.to_string(),
        private,
        co_admins: Vec::new(),
        keep_mods: false,
    };
    Ok(fork_journal(home, &store, me, identities, &plan)?)
}
