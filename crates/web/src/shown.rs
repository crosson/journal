//! Which journals the pages show: the ones the operator listed, and never
//! a private one to someone not signed in (SPEC §6.7).

use journal_core::Id;
use journal_daemon::hex::digest_hex;
use journal_daemon::info::description_of;
use journal_daemon::server::Served;
use journal_sync::live::{Announcer, SyncSoon};
use journal_sync::net::Shared;

use crate::names::NameCache;

/// A journal anyone may read here.
pub struct Shown {
    pub id: Id,
    pub name: String,
    pub description: String,
    /// The journal itself, shared with sync.
    pub local: Shared,
    pub names: NameCache,
    /// Asks sync to share a new identity log right away. None in tests.
    pub sync_soon: Option<SyncSoon>,
    /// Tells peers about a new entry (SPEC §14.4). None in tests.
    pub announcer: Option<Announcer>,
}

impl Shown {
    /// Tell peers about entries a browser just handed in.
    pub fn announce(&self, ids: &[Id]) {
        if let Some(announcer) = &self.announcer {
            announcer.send(ids);
        }
    }
}

#[derive(Default)]
pub struct Picked {
    pub shown: Vec<Shown>,
    /// Listed journals that can't be shown, as "which: why".
    pub problems: Vec<String>,
}

/// These journals, in this order.
pub fn pick(served: &[Served], wanted: &[Id]) -> Picked {
    let mut picked = Picked::default();
    for id in wanted {
        if picked.shown.iter().any(|s| s.id == *id) {
            continue;
        }
        match pick_one(served, id) {
            Ok(journal) => picked.shown.push(journal),
            Err(why) => picked.problems.push(format!("{}: {why}", digest_hex(id))),
        }
    }
    picked
}

fn pick_one(served: &[Served], id: &Id) -> Result<Shown, String> {
    let found = served
        .iter()
        .find(|s| s.id == *id)
        .ok_or("we don't have it yet")?;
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
        local: found.local.clone(),
        names: NameCache::default(),
        sync_soon: None,
        announcer: None,
    })
}
