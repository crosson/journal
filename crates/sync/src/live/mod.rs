//! Live updates (SPEC §14.4). Public journals share `ANNOUNCE` on a gossip
//! topic; hearing about something new starts a normal sync with the peer
//! that passed it on, so gossip never brings data in by itself. Every
//! journal also re-syncs with known peers on a timer, which fills in
//! missed gossip. Private journals use only the timer: their topic would
//! show non-members who is active (SPEC §14.7).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iroh::{Endpoint, EndpointAddr, EndpointId};
use iroh_gossip::{Event, Gossip, GossipReceiver, GossipSender, TopicId};
use journal_core::Id;
use n0_future::StreamExt;
use tokio::task::JoinHandle;

use crate::blocks::Blocks;
use crate::net::{NetError, Shared, Synced, misbehaved, sync_scored};
use crate::wire::{Message, decode_message, encode_frame};

mod schedule;
mod scores;

pub use schedule::{Limits, MAX_TRIES, Peer, Schedule, wait_after};
pub use scores::{RESYNC_PEERS, START, TOP};

/// IDs per gossip message, to stay under gossip's message size.
const IDS_PER_ANNOUNCE: usize = 100;

#[derive(Debug, Clone, Copy)]
pub struct LiveConfig {
    pub limits: Limits,
    /// How often to re-sync with a few known peers (SPEC §14.2).
    pub resync_every: Duration,
    /// Up to this much more, at random, so peers don't all come at once.
    pub resync_jitter: Duration,
    /// How often to look for syncs that are due.
    pub tick: Duration,
}

impl Default for LiveConfig {
    fn default() -> Self {
        LiveConfig {
            limits: Limits::default(),
            resync_every: Duration::from_secs(120),
            resync_jitter: Duration::from_secs(30),
            tick: Duration::from_secs(1),
        }
    }
}

/// The gossip topic of a public journal.
pub fn topic_for(journal: &Id) -> TopicId {
    let mut data = b"jrnl gossip v1\0".to_vec();
    data.extend_from_slice(&journal.to_bytes());
    TopicId::from_bytes(*Id::hash_of(&data).digest())
}

/// Asks one journal's live sync to sync with every known peer soon.
#[derive(Clone)]
pub struct SyncSoon(Arc<Mutex<Schedule>>);

impl SyncSoon {
    pub fn ask(&self) {
        if let Ok(mut schedule) = self.0.lock() {
            schedule.resync_all();
        }
    }
}

/// Tells a public journal's gossip topic about new entries (SPEC §14.4).
#[derive(Clone)]
pub struct Announcer(GossipSender);

impl Announcer {
    /// Send in the background, so a caller holding a lock never waits.
    /// A lost announce is harmless: the next re-sync fills the gap.
    pub fn send(&self, ids: &[Id]) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let sender = self.0.clone();
        let ids = ids.to_vec();
        runtime.spawn(async move {
            let _ = broadcast(&sender, &ids).await;
        });
    }
}

/// One journal, kept up to date. Stops when dropped.
pub struct Live {
    sender: Option<GossipSender>,
    schedule: Arc<Mutex<Schedule>>,
    tasks: Vec<JoinHandle<()>>,
}

impl Live {
    /// Start keeping `local` up to date with these peers, and any others
    /// we meet on the gossip topic.
    pub async fn start(
        endpoint: Endpoint,
        gossip: &Gossip,
        local: Shared,
        peers: &[Peer],
        config: LiveConfig,
        blocks: Blocks,
    ) -> Result<Live, NetError> {
        let mut schedule = Schedule::new(config.limits, blocks);
        for peer in peers {
            schedule.add_peer(*peer);
        }
        let schedule = Arc::new(Mutex::new(schedule));
        let (journal, private) = {
            let mut local = lock(&local)?;
            for peer in peers {
                local.peers.add(*peer, None);
            }
            (local.store.id(), local.store.is_private())
        };
        let mut tasks = Vec::new();
        let mut sender = None;
        if !private {
            let bootstrap: Vec<EndpointId> = peers
                .iter()
                .filter_map(|peer| EndpointId::from_bytes(peer).ok())
                .collect();
            let topic = gossip
                .subscribe(topic_for(&journal), bootstrap)
                .await
                .map_err(|e| NetError::Connect(e.to_string()))?;
            let (gossip_sender, receiver) = topic.split();
            sender = Some(gossip_sender);
            tasks.push(tokio::spawn(listen(
                receiver,
                local.clone(),
                schedule.clone(),
            )));
        }
        tasks.push(tokio::spawn(run_syncs(
            endpoint,
            local,
            schedule.clone(),
            config,
        )));
        Ok(Live {
            sender,
            schedule,
            tasks,
        })
    }

    /// Tell the topic about new entries we placed.
    pub async fn announce(&self, ids: &[Id]) -> Result<(), NetError> {
        match &self.sender {
            Some(sender) => broadcast(sender, ids).await,
            None => Ok(()),
        }
    }

    /// A handle that announces, for code that doesn't hold this. None for
    /// a private journal, which has no topic.
    pub fn announcer(&self) -> Option<Announcer> {
        self.sender.clone().map(Announcer)
    }

    /// Sync with every known peer at the next tick, not at the next timer.
    /// For entries gossip doesn't carry, like a new cert in your log.
    pub fn sync_soon(&self) {
        self.sync_soon_handle().ask();
    }

    /// A handle that does `sync_soon`, for code that doesn't hold this.
    pub fn sync_soon_handle(&self) -> SyncSoon {
        SyncSoon(self.schedule.clone())
    }

    /// Public journals use gossip; private ones only re-sync on a timer.
    pub fn uses_gossip(&self) -> bool {
        self.sender.is_some()
    }

    /// Are we ignoring this peer for misbehaving?
    pub fn is_blocked(&self, peer: &Peer) -> bool {
        self.schedule
            .lock()
            .is_ok_and(|s| s.is_blocked(peer, Instant::now()))
    }

    /// The peers we know of for this journal.
    pub fn peers(&self) -> Vec<Peer> {
        self.schedule
            .lock()
            .map(|s| s.known().iter().copied().collect())
            .unwrap_or_default()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

async fn broadcast(sender: &GossipSender, ids: &[Id]) -> Result<(), NetError> {
    for chunk in ids.chunks(IDS_PER_ANNOUNCE) {
        let frame = encode_frame(&Message::Announce {
            ids: chunk.to_vec(),
        })
        .map_err(NetError::Wire)?;
        sender
            .broadcast(frame[4..].to_vec().into())
            .await
            .map_err(|e| NetError::Stream(e.to_string()))?;
    }
    Ok(())
}

fn lock<T>(shared: &Mutex<T>) -> Result<MutexGuard<'_, T>, NetError> {
    shared.lock().map_err(|_| NetError::Poisoned)
}

/// Hear announces and new neighbors on the topic. Anything that isn't a
/// well-formed `ANNOUNCE` is ignored: the peer that passed it on may not be
/// the one who made it.
async fn listen(mut receiver: GossipReceiver, local: Shared, schedule: Arc<Mutex<Schedule>>) {
    while let Some(event) = receiver.next().await {
        let Ok(event) = event else {
            continue;
        };
        match event {
            Event::Received(message) => {
                let Ok(Message::Announce { ids }) = decode_message(&message.content) else {
                    continue;
                };
                let Ok(missing) = unknown(&local, &ids) else {
                    return;
                };
                let peer = *message.delivered_from.as_bytes();
                if let Ok(mut schedule) = schedule.lock() {
                    schedule.announced(peer, &missing, Instant::now());
                }
            }
            Event::NeighborUp(id) => {
                if let Ok(mut local) = local.lock() {
                    local.peers.add(*id.as_bytes(), None);
                }
            }
            _ => {}
        }
    }
}

/// Start whatever syncs are due, every tick; re-sync with a few now and
/// then (SPEC §14.2).
async fn run_syncs(
    endpoint: Endpoint,
    local: Shared,
    schedule: Arc<Mutex<Schedule>>,
    config: LiveConfig,
) {
    let mut tick = tokio::time::interval(config.tick);
    let mut next_resync = Instant::now() + resync_wait(&config);
    // Try everyone once at the start, however often they missed before.
    if let Ok(mut schedule) = schedule.lock() {
        schedule.resync_all();
    }
    loop {
        tick.tick().await;
        // The journal's known peers decide who we sync with.
        let peers = match local.lock() {
            Ok(local) => local.peers.ids(),
            Err(_) => return,
        };
        let due = {
            let Ok(mut schedule) = schedule.lock() else {
                return;
            };
            schedule.set_peers(&peers);
            if Instant::now() >= next_resync {
                schedule.resync_some(Instant::now(), random_u64());
                next_resync = Instant::now() + resync_wait(&config);
            }
            schedule.due(Instant::now())
        };
        for peer in due {
            let job = sync_one(endpoint.clone(), local.clone(), schedule.clone(), peer);
            tokio::spawn(job);
        }
    }
}

async fn sync_one(endpoint: Endpoint, local: Shared, schedule: Arc<Mutex<Schedule>>, peer: Peer) {
    let synced = match EndpointId::from_bytes(&peer) {
        Ok(id) => sync_scored(&endpoint, EndpointAddr::new(id), &local).await,
        Err(_) => Synced {
            result: Err(NetError::Connect("not a node ID".to_string())),
            peer_was_current: None,
        },
    };
    let Synced {
        result,
        peer_was_current,
    } = synced;
    let misbehaved = misbehaved(&result);
    let blocked_us = matches!(result, Err(NetError::BlockedUs));
    let misses = match local.lock() {
        Ok(mut local) if result.is_ok() => {
            local.peers.reached(&peer);
            0
        }
        Ok(mut local) => local.peers.missed(&peer),
        Err(_) => return,
    };
    let Ok(mut schedule) = schedule.lock() else {
        return;
    };
    match misses {
        0 => schedule.reached(&peer),
        n => schedule.missed(peer, n, Instant::now()),
    }
    // What reconciling found counts, even if a later step failed. Not
    // reached, or turned away before reconciling: not up to date.
    schedule.scored(peer, peer_was_current == Some(true));
    if blocked_us {
        schedule.blocked_us(peer, Instant::now());
    }
    let waiting = schedule.waiting_on(&peer);
    let still_missing: BTreeSet<Id> = unknown(&local, &waiting)
        .unwrap_or_default()
        .into_iter()
        .collect();
    schedule.finished(peer, &still_missing, misbehaved, Instant::now());
}

/// The wait until the next timed re-sync: the usual gap, plus a random
/// part so peers spread out.
fn resync_wait(config: &LiveConfig) -> Duration {
    let jitter_ms = u64::try_from(config.resync_jitter.as_millis()).unwrap_or(u64::MAX);
    let extra = match jitter_ms {
        0 => 0,
        most => random_u64() % most.saturating_add(1),
    };
    config.resync_every + Duration::from_millis(extra)
}

/// A random number for picking peers and waits. If the system has no
/// randomness to give, a fixed one is fine: nothing secret rides on it.
fn random_u64() -> u64 {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    u64::from_le_bytes(bytes)
}

/// Of these IDs, the ones we don't hold yet.
fn unknown(local: &Shared, ids: &[Id]) -> Result<Vec<Id>, NetError> {
    let local = lock(local)?;
    Ok(ids
        .iter()
        .filter(|id| !local.store.knows(id))
        .copied()
        .collect())
}
