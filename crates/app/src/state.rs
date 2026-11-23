//! What the app holds while it runs: your home folder, the journal you
//! have open, and the change watcher.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use journal_core::Id;
use journal_daemon::Home;
use journal_daemon::alerts::Alerts;
use journal_daemon::petnames::{self, Petnames};
use journal_daemon::settings::{self, Settings};
use journal_sync::net::Shared;
use journal_sync::session::Local;

/// One open journal, shared with sync.
pub struct Opened {
    pub id: Id,
    pub folder: PathBuf,
    pub local: Shared,
    pub settings: Settings,
}

impl Opened {
    /// The journal itself. A crash in sync while holding it ends here.
    pub fn local(&self) -> Result<MutexGuard<'_, Local>, String> {
        self.local
            .lock()
            .map_err(|_| "the journal stopped working; please restart".to_string())
    }

    pub fn save_settings(&self) -> Result<(), String> {
        settings::save(&self.folder, &self.settings).map_err(|e| e.to_string())
    }
}

pub struct AppState {
    pub home: Home,
    pub alerts: Alerts,
    open: Mutex<Option<Opened>>,
    /// Your names for people, across all journals.
    petnames: Mutex<Petnames>,
}

impl AppState {
    pub fn new(home: Home) -> AppState {
        // A petname file we can't read means none yet; never fail to start.
        let names = petnames::load(&home).unwrap_or_default();
        AppState {
            home,
            alerts: Alerts::new(),
            open: Mutex::new(None),
            petnames: Mutex::new(names),
        }
    }

    /// Your petnames. They hold no half-done state, so a poisoned lock is
    /// still good to use.
    pub fn petnames(&self) -> MutexGuard<'_, Petnames> {
        self.petnames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The open journal slot. It holds no half-done state, so a poisoned
    /// lock is still good to use.
    pub fn slot(&self) -> MutexGuard<'_, Option<Opened>> {
        self.open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `JOURNAL_HOME` if set, else `~/.journal`, as the CLI uses.
pub fn find_home() -> Option<Home> {
    if let Some(dir) = std::env::var_os("JOURNAL_HOME") {
        return Some(Home::at(PathBuf::from(dir)));
    }
    let home = std::env::var_os("HOME")?;
    Some(Home::at(PathBuf::from(home).join(".journal")))
}
