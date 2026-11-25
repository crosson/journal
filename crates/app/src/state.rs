//! What the app holds while it runs: your home folder, the journal you
//! have open, and the change watcher.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use tokio::sync::watch;

use journal_core::Id;
use journal_daemon::Home;
use journal_daemon::alerts::Alerts;
use journal_daemon::home::default_home;
use journal_daemon::mutes::{self, Muted, Mutes};
use journal_daemon::people_search::Candidate;
use journal_daemon::petnames::{self, Petnames};
use journal_daemon::server::Server;
use journal_daemon::settings::{self, Settings};
use journal_sync::net::Shared;
use journal_sync::session::Local;

/// One open journal, shared with sync.
pub struct Opened {
    pub id: Id,
    pub folder: PathBuf,
    pub local: Shared,
    pub settings: Settings,
    /// Members and their names, for the mention picker. Made on the first
    /// `@`, then kept a while so each keystroke is quick.
    pub people: Option<PeopleList>,
}

pub struct PeopleList {
    pub made: Instant,
    pub members: usize,
    pub list: Vec<Candidate>,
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
    /// The sync node, serving every journal here. None until it starts,
    /// and after it stops.
    server: Mutex<Option<Server>>,
    /// True once the node has started, or failed to.
    ready: watch::Sender<bool>,
    open: Mutex<Option<Opened>>,
    /// Your names for people, across all journals.
    petnames: Mutex<Petnames>,
    /// People you muted, across all journals (SPEC §9.5).
    mutes: Mutex<Mutes>,
}

impl AppState {
    pub fn new(home: Home) -> AppState {
        // A petname file we can't read means none yet; never fail to start.
        let names = petnames::load(&home).unwrap_or_default();
        let muted = mutes::load(&home).unwrap_or_default();
        AppState {
            home,
            alerts: Alerts::new(),
            server: Mutex::new(None),
            ready: watch::Sender::new(false),
            open: Mutex::new(None),
            petnames: Mutex::new(names),
            mutes: Mutex::new(muted),
        }
    }

    /// The node started (Some) or could not (None). Either way, journals
    /// may open now.
    pub fn set_server(&self, server: Option<Server>) {
        *self.server() = server;
        self.ready.send_replace(true);
    }

    /// Wait until the node has started or failed to.
    pub async fn wait_ready(&self) {
        let mut ready = self.ready.subscribe();
        // An error means the sender is gone, which can't happen while we
        // hold the state; either way, there is nothing more to wait for.
        let _ = ready.wait_for(|started| *started).await;
    }

    /// Has the node started, or failed to?
    pub fn is_ready(&self) -> bool {
        *self.ready.borrow()
    }

    /// Stop the node, for when the app closes.
    pub fn take_server(&self) -> Option<Server> {
        self.server().take()
    }

    /// The sync node, if it runs. It holds no half-done state, so a
    /// poisoned lock is still good to use.
    pub fn server(&self) -> MutexGuard<'_, Option<Server>> {
        self.server
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Your petnames. They hold no half-done state, so a poisoned lock is
    /// still good to use.
    pub fn petnames(&self) -> MutexGuard<'_, Petnames> {
        self.petnames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// People you muted. Like petnames, a poisoned lock is still good.
    pub fn mutes(&self) -> MutexGuard<'_, Mutes> {
        self.mutes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What to leave out in a journal: people you muted, and posts you
    /// hid there.
    pub fn muted(&self, opened: &Opened) -> Muted {
        Muted {
            people: self.mutes().people(),
            posts: opened.settings.hidden(),
        }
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
    default_home()
}
