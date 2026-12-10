//! What the app holds while it runs: your home folder, the journal you
//! have open, and the change watcher.

use std::collections::{BTreeMap, HashMap};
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

use crate::people::{ProfileOut, ProfilesOut};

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
    /// Everyone's display names and bios, read once and kept.
    profile_cache: Mutex<ProfileCache>,
    /// External image fetches that the reader may cancel by closing a post.
    image_requests: Mutex<HashMap<String, watch::Sender<bool>>>,
}

/// Display names and bios, kept so a redraw doesn't read every file.
#[derive(Default)]
pub struct ProfileCache {
    /// The journal and its profile count these were read for.
    made_for: Option<(Id, u64)>,
    /// Goes up each time they are read again; the page keeps the last one.
    stamp: u64,
    profiles: BTreeMap<String, ProfileOut>,
}

impl ProfileCache {
    /// The names, read again only if `made_for` changed. None in place of
    /// the names when the page's copy (`since`) is still current.
    pub fn get(
        &mut self,
        made_for: (Id, u64),
        since: Option<u64>,
        read: impl FnOnce() -> Result<BTreeMap<String, ProfileOut>, String>,
    ) -> Result<ProfilesOut, String> {
        if self.made_for != Some(made_for) {
            self.profiles = read()?;
            self.made_for = Some(made_for);
            self.stamp += 1;
        }
        let changed = since != Some(self.stamp);
        Ok(ProfilesOut {
            stamp: self.stamp,
            profiles: changed.then(|| self.profiles.clone()),
        })
    }

    /// Read them again next time.
    pub fn forget(&mut self) {
        self.made_for = None;
    }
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
            profile_cache: Mutex::new(ProfileCache::default()),
            image_requests: Mutex::new(HashMap::new()),
        }
    }

    pub fn start_image_request(&self, id: String) -> Result<watch::Receiver<bool>, String> {
        let mut requests = self
            .image_requests
            .lock()
            .map_err(|_| "image loading stopped; please restart".to_string())?;
        if let Some(cancel) = requests.get(&id) {
            return Ok(cancel.subscribe());
        }
        let (cancel, receiver) = watch::channel(false);
        requests.insert(id, cancel);
        Ok(receiver)
    }

    pub fn cancel_image_request(&self, id: &str) -> Result<(), String> {
        let mut requests = self
            .image_requests
            .lock()
            .map_err(|_| "image loading stopped; please restart".to_string())?;
        if let Some(cancel) = requests.get(id) {
            cancel.send_replace(true);
        } else {
            let (cancel, _) = watch::channel(true);
            requests.insert(id.to_owned(), cancel);
        }
        Ok(())
    }

    pub fn finish_image_request(&self, id: &str) {
        if let Ok(mut requests) = self.image_requests.lock() {
            requests.remove(id);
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

    /// Kept display names. Nothing half-done lives here either.
    pub fn profile_cache(&self) -> MutexGuard<'_, ProfileCache> {
        self.profile_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Read display names again next time: yours just changed.
    pub fn forget_profiles(&self) {
        self.profile_cache().forget();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn names(name: &str) -> Result<BTreeMap<String, ProfileOut>, String> {
        let out = ProfileOut {
            display_name: Some(name.to_string()),
            bio: None,
        };
        Ok(BTreeMap::from([("ab".to_string(), out)]))
    }

    fn name_in(out: &ProfilesOut) -> Option<String> {
        out.profiles.as_ref()?.get("ab")?.display_name.clone()
    }

    #[test]
    fn names_are_read_once_and_sent_only_when_changed() {
        let journal = Id::hash_of(b"club");
        let mut cache = ProfileCache::default();
        let first = cache.get((journal, 0), None, || names("Sam")).unwrap();
        assert_eq!(name_in(&first).as_deref(), Some("Sam"));

        let again = cache
            .get((journal, 0), Some(first.stamp), || panic!("read again"))
            .unwrap();
        assert!(again.profiles.is_none(), "the page has these");
        assert_eq!(again.stamp, first.stamp);

        let other_page = cache
            .get((journal, 0), None, || panic!("read again"))
            .unwrap();
        assert_eq!(name_in(&other_page).as_deref(), Some("Sam"), "kept copy");

        let changed = cache
            .get((journal, 1), Some(first.stamp), || names("Samuel"))
            .unwrap();
        assert_eq!(name_in(&changed).as_deref(), Some("Samuel"));
        assert_ne!(changed.stamp, first.stamp);
    }

    #[test]
    fn another_journal_or_your_own_new_name_reads_again() {
        let mut cache = ProfileCache::default();
        let first = cache
            .get((Id::hash_of(b"a"), 0), None, || names("Sam"))
            .unwrap();
        let other = cache
            .get((Id::hash_of(b"b"), 0), Some(first.stamp), || names("Jo"))
            .unwrap();
        assert_eq!(
            name_in(&other).as_deref(),
            Some("Jo"),
            "same count, new journal"
        );
        cache.forget();
        let mine = cache
            .get((Id::hash_of(b"b"), 0), Some(other.stamp), || names("Me"))
            .unwrap();
        assert_eq!(name_in(&mine).as_deref(), Some("Me"));
    }
}
