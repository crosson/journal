//! "Journal X changed" alerts, so the app knows when to look again.
//! A watcher looks at each journal's change count every so often.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use journal_core::Id;
use journal_sync::net::Shared;
use tokio::sync::mpsc;

/// How often the watcher looks.
pub const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Alerts waiting for the app. Past this, the watcher waits for the app.
const WAITING_ALERTS: usize = 16;

struct Watched {
    id: Id,
    local: Shared,
    /// The change count when we last looked.
    seen: u64,
}

/// The journals being watched. Clones share the same list.
#[derive(Clone, Default)]
pub struct Alerts {
    watched: Arc<Mutex<Vec<Watched>>>,
}

impl Alerts {
    pub fn new() -> Alerts {
        Alerts::default()
    }

    /// Start watching a journal. Watching it again swaps in this copy,
    /// as when it was closed and opened again.
    pub fn watch(&self, id: Id, local: Shared) {
        let seen = match local.lock() {
            Ok(local) => local.store.change_count(),
            Err(_) => 0,
        };
        let mut watched = self.list();
        watched.retain(|w| w.id != id);
        watched.push(Watched { id, local, seen });
    }

    pub fn stop_watching(&self, id: &Id) {
        self.list().retain(|w| w.id != *id);
    }

    /// The journals that changed since the last look. A journal busy with
    /// sync right now is skipped; the next look will catch it.
    pub fn changed(&self) -> Vec<Id> {
        let mut found = Vec::new();
        for watched in self.list().iter_mut() {
            // Busy, or a sync session panicked while holding it: skip it.
            let Ok(local) = watched.local.try_lock() else {
                continue;
            };
            let count = local.store.change_count();
            drop(local);
            if count != watched.seen {
                watched.seen = count;
                found.push(watched.id);
            }
        }
        found
    }

    /// Look every `every` and send each changed journal's ID. Stops when
    /// the receiver is dropped. Must run inside a tokio runtime.
    pub fn start(&self, every: Duration) -> mpsc::Receiver<Id> {
        let (send, receive) = mpsc::channel(WAITING_ALERTS);
        let alerts = self.clone();
        tokio::spawn(async move {
            let mut ticks = tokio::time::interval(every);
            loop {
                ticks.tick().await;
                if send.is_closed() {
                    return;
                }
                for id in alerts.changed() {
                    if send.send(id).await.is_err() {
                        return;
                    }
                }
            }
        });
        receive
    }

    /// The list, even if a panic left its lock poisoned: it holds no
    /// half-done state, so it is still good.
    fn list(&self) -> MutexGuard<'_, Vec<Watched>> {
        self.watched
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
