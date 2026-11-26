//! Which journals this computer keeps (SPEC §12.2): put away, bring back,
//! and delete from here. Local only: nobody is told, and it isn't leaving.

use std::io::Write;

use journal_daemon::Home;
use journal_daemon::delete_local::{delete_local, sharing_key};
use journal_daemon::journals;
use journal_daemon::put_away;

use crate::args::Command;
use crate::error::CliError;

pub fn run_keeping(home: &Home, command: Command, out: &mut impl Write) -> Result<(), CliError> {
    crate::seed_file::read_seed(home)?;
    match command {
        Command::PutAway { journal } => {
            let id = journals::find(home, &journal)?;
            put_away::put_away(home, &id)?;
            writeln!(
                out,
                "Put away. It won't sync until: journal {journal} bring-back"
            )?;
        }
        Command::BringBack { journal } => {
            let id = journals::find(home, &journal)?;
            put_away::bring_back(home, &id)?;
            writeln!(out, "Brought back. It syncs again when serve runs.")?;
        }
        Command::DeleteLocal { journal, sure } => delete(home, &journal, sure, out)?,
        _ => {}
    }
    Ok(())
}

/// Say what would go, then do it only with --sure.
fn delete(home: &Home, journal: &str, sure: bool, out: &mut impl Write) -> Result<(), CliError> {
    let id = journals::find(home, journal)?;
    let keeping: Vec<String> = sharing_key(home, &id)?
        .into_iter()
        .map(|j| j.name)
        .collect();
    let key = match keeping.is_empty() {
        true => "Your key for it goes too, for good.".to_string(),
        false => format!("Your key stays: {} uses it too.", keeping.join(", ")),
    };
    if !sure {
        writeln!(
            out,
            "This deletes {journal} from this computer: its posts and your settings. \
             It can't be undone here; coming back needs a new invite. {key}\n\
             To go ahead: journal {journal} delete-local --sure"
        )?;
        return Ok(());
    }
    delete_local(home, &id)?;
    writeln!(out, "Deleted {journal} from this computer. {key}")?;
    Ok(())
}
