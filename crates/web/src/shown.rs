//! Which journals the pages show: the ones the operator listed, and never
//! a private one to someone not signed in (SPEC §6.7).

use journal_core::Id;
use journal_daemon::hex::digest_hex;
use journal_daemon::info::description_of;
use journal_daemon::server::Served;

/// A journal anyone may read here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub id: Id,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Default)]
pub struct Picked {
    pub shown: Vec<Shown>,
    /// Listed journals that can't be shown, as "which: why".
    pub problems: Vec<String>,
}

/// The served journals whose IDs start with one of `starts`, in that order.
pub fn pick(served: &[Served], starts: &[String]) -> Picked {
    let mut picked = Picked::default();
    for start in starts {
        match pick_one(served, start) {
            Ok(journal) if picked.shown.contains(&journal) => {}
            Ok(journal) => picked.shown.push(journal),
            Err(why) => picked.problems.push(format!("{start}: {why}")),
        }
    }
    picked
}

fn pick_one(served: &[Served], start: &str) -> Result<Shown, String> {
    let matches: Vec<&Served> = served
        .iter()
        .filter(|s| digest_hex(&s.id).starts_with(start))
        .collect();
    let found = match matches.as_slice() {
        [one] => one,
        [] => return Err("there is no such journal here".to_string()),
        _ => return Err("more than one journal matches".to_string()),
    };
    let local = found
        .local
        .lock()
        .map_err(|_| "a sync crashed".to_string())?;
    if local.store.is_private() {
        return Err("it is private".to_string());
    }
    Ok(Shown {
        id: found.id,
        name: found.name.clone(),
        description: description_of(&local.store).map_err(|e| e.to_string())?,
    })
}
