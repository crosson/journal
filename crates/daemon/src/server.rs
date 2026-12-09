//! Serving every journal in a home, live (SPEC §14): what `journal serve`
//! and the app both do. Each journal is shared with sync, so the app's
//! own writes and incoming entries go through one lock.

use std::time::Instant;

use journal_core::Id;
use journal_store::Laps;
use journal_sync::live::LiveConfig;
use journal_sync::net::Shared;

use crate::blocked_nodes;
use crate::error::DaemonError;
use crate::follow;
use crate::hex::digest_hex;
use crate::home::Home;
use crate::journals;
use crate::known_peers;
use crate::links::Link;
use crate::network_limits;
use crate::node::{Network, Node, PeerAddr};
use crate::node_key::node_key;
use crate::peer::Via;
use crate::put_away;
use crate::unreached::{Unreached, UnreachedList};

/// One journal being served.
pub struct Served {
    pub id: Id,
    pub name: String,
    pub local: Shared,
    /// How many peers we knew for it when we started.
    pub peers: usize,
    /// How long each part of opening it took.
    pub laps: Laps,
}

pub struct Server {
    node: Node,
    served: Vec<Served>,
    /// Journals that would not open, as "name: why". The rest still run.
    pub problems: Vec<String>,
    /// When every journal was served, so a quiet start isn't called offline.
    pub started: Instant,
    /// Journals to follow that no peer answered for yet.
    unreached: UnreachedList,
}

/// This home's node, with its saved limits and the nodes you blocked.
pub async fn start_node(home: &Home, network: Network) -> Result<Node, DaemonError> {
    let node = Node::start_with(node_key(home)?, network, network_limits::load(home))
        .await
        .map_err(|e| DaemonError::Network(e.to_string()))?;
    node.blocks().set_by_hand(blocked_nodes::load(home));
    Ok(node)
}

impl Server {
    /// Start the node and serve every journal in this home.
    pub async fn start(home: &Home, network: Network) -> Result<Server, DaemonError> {
        // On the app's first run the folders aren't there yet.
        home.make_folders()?;
        let node = start_node(home, network).await?;
        let mut server = Server {
            node,
            served: Vec::new(),
            problems: Vec::new(),
            started: Instant::now(),
            unreached: UnreachedList::default(),
        };
        for info in put_away::shown(home)? {
            if let Err(error) = server.add(home, &info.id, &info.name).await {
                server.problems.push(format!("{}: {error}", info.name));
            }
        }
        server.started = Instant::now();
        Ok(server)
    }

    /// Serve one more journal, such as one just founded or joined.
    pub async fn add(&mut self, home: &Home, id: &Id, name: &str) -> Result<(), DaemonError> {
        let mut laps = Laps::start();
        let known = known_peers::load(home, id)?;
        let local = if follow::is_followed(home, id) {
            follow::open_followed(home, id, known, &mut laps)?
        } else {
            let open = journals::open_timed(home, &digest_hex(id), &mut laps)?;
            journals::share(home, open, known)?
        };
        let peers = known_list(&local);
        self.node
            .serve(local.clone(), &peers, LiveConfig::default())
            .await
            .map_err(|e| DaemonError::Network(e.to_string()))?;
        laps.lap("start sync");
        self.served.push(Served {
            id: *id,
            name: name.to_string(),
            local,
            peers: peers.len(),
            laps,
        });
        Ok(())
    }

    /// Follow a public journal, if we don't serve it yet, and serve it.
    /// If no peer answers, it is tried again later: see `retry_follows`.
    pub async fn follow(
        &mut self,
        home: &Home,
        link: &Link,
        via: Option<Via>,
    ) -> Result<(), DaemonError> {
        if self.journal(&link.journal).is_some() {
            return Ok(());
        }
        let followed = self.follow_now(home, link, via).await;
        match &followed {
            Err(DaemonError::Network(why)) => {
                self.unreached
                    .missed(link, via, why.clone(), Instant::now());
            }
            // Reached, or something waiting won't fix.
            _ => self.unreached.remove(&link.journal),
        }
        followed
    }

    async fn follow_now(
        &mut self,
        home: &Home,
        link: &Link,
        via: Option<Via>,
    ) -> Result<(), DaemonError> {
        let name = follow::follow_online(home, link, via, &self.node).await?;
        self.add(home, &link.journal, &name).await
    }

    /// Journals to follow that no peer answered for yet.
    pub fn unreached(&self) -> &[Unreached] {
        self.unreached.all()
    }

    /// Try again each journal not reached yet whose wait is over at `now`.
    /// Returns the ones now served.
    pub async fn retry_follows(&mut self, home: &Home, now: Instant) -> Vec<Id> {
        let mut reached = Vec::new();
        for waiting in self.unreached.due(now) {
            let journal = waiting.journal();
            if self.follow(home, &waiting.link, waiting.via).await.is_ok() {
                reached.push(journal);
            }
        }
        reached
    }

    /// Stop serving a journal, saving who we met there first.
    pub fn remove(&mut self, home: &Home, id: &Id) -> Result<(), DaemonError> {
        let Some(at) = self.served.iter().position(|s| s.id == *id) else {
            return Ok(());
        };
        save_peers_of(home, &self.served[at])?;
        self.node
            .unserve(id)
            .map_err(|e| DaemonError::Network(e.to_string()))?;
        self.served.remove(at);
        Ok(())
    }

    pub fn served(&self) -> &[Served] {
        &self.served
    }

    /// The shared journal with this ID, if we serve it.
    pub fn journal(&self, id: &Id) -> Option<Shared> {
        self.served
            .iter()
            .find(|s| s.id == *id)
            .map(|s| s.local.clone())
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    /// Remember who we met, for next time.
    pub fn save_peers(&self, home: &Home) -> Result<(), DaemonError> {
        for served in &self.served {
            save_peers_of(home, served)?;
        }
        Ok(())
    }

    /// Save peers, then close connections politely.
    pub async fn close(self, home: &Home) -> Result<(), DaemonError> {
        let saved = self.save_peers(home);
        self.node.close().await;
        saved
    }
}

fn save_peers_of(home: &Home, served: &Served) -> Result<(), DaemonError> {
    let local = served
        .local
        .lock()
        .map_err(|_| DaemonError::Network("a sync crashed".to_string()))?;
    known_peers::save(home, &served.id, &local.peers)
}

/// The peers a journal knows, as the node dials them.
pub fn known_list(local: &Shared) -> Vec<PeerAddr> {
    local.lock().map_or(Vec::new(), |l| {
        l.peers
            .all()
            .iter()
            .map(|p| PeerAddr {
                id: p.id,
                addr: p.addr,
            })
            .collect()
    })
}
