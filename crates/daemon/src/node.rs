//! The sync node: one endpoint, one node key, serving every journal it is
//! given and keeping each up to date (SPEC §14).

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::presets;
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use iroh_gossip::Gossip;
use journal_core::Id;
use journal_sync::blocks::Blocks;
use journal_sync::gate::Gate;
use journal_sync::join::{JoinLogin, Start, fetch_start};
use journal_sync::limits::NetLimits;
use journal_sync::live::{Announcer, Live, LiveConfig, Peer, SyncSoon};
use journal_sync::net::{ALPN, Ending, Journals, NetError, Shared, SyncProtocol, sync_with};

/// How the node finds and reaches peers (SPEC §14.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// number0's public relays and DNS lookup: works across the internet.
    Internet,
    /// No relays and no lookup: peers must come with an address. For a
    /// LAN with no internet, and for tests. Port 0 picks any free port.
    Lan { port: u16 },
}

/// A peer's node ID, maybe with an address to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerAddr {
    pub id: Peer,
    pub addr: Option<SocketAddr>,
}

#[derive(Debug)]
pub enum NodeError {
    Bind(String),
    BadNodeId,
    Net(NetError),
}

impl fmt::Display for NodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeError::Bind(why) => write!(f, "could not start the network: {why}"),
            NodeError::BadNodeId => write!(f, "that is not a node ID"),
            NodeError::Net(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for NodeError {}

impl From<NetError> for NodeError {
    fn from(error: NetError) -> Self {
        NodeError::Net(error)
    }
}

/// The node ID that goes with a node key.
pub fn node_id(node_key: &[u8; 32]) -> Peer {
    *SecretKey::from_bytes(node_key).public().as_bytes()
}

pub struct Node {
    endpoint: Endpoint,
    gossip: Gossip,
    router: Router,
    /// Addresses we were told, so peers can be reached without lookup.
    addresses: MemoryLookup,
    journals: Journals,
    /// Each journal's live sync, by journal ID.
    lives: Vec<(Id, Live)>,
    /// Nodes we ignore, shared by every journal.
    blocks: Blocks,
}

impl Node {
    /// Start the node with this node key (SPEC §4.9: one per client).
    pub async fn start(node_key: [u8; 32], network: Network) -> Result<Node, NodeError> {
        Node::start_with(node_key, network, NetLimits::default()).await
    }

    /// The same, with our own limits on sessions and blocks.
    pub async fn start_with(
        node_key: [u8; 32],
        network: Network,
        limits: NetLimits,
    ) -> Result<Node, NodeError> {
        let addresses = MemoryLookup::new();
        let builder = match network {
            Network::Internet => Endpoint::builder(presets::N0),
            Network::Lan { port } => {
                let any = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port));
                Endpoint::builder(presets::Minimal)
                    .bind_addr(any)
                    .map_err(|e| NodeError::Bind(e.to_string()))?
            }
        };
        let endpoint = builder
            .secret_key(SecretKey::from_bytes(&node_key))
            .address_lookup(addresses.clone())
            .bind()
            .await
            .map_err(|e| NodeError::Bind(e.to_string()))?;
        let journals = Journals::new();
        let blocks = Blocks::with_room(limits.remembered);
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let gate = Gate::new(limits.sessions, limits.sessions_each);
        let protocol =
            SyncProtocol::with_gate(endpoint.clone(), journals.clone(), blocks.clone(), gate);
        let router = Router::builder(endpoint.clone())
            .accept(ALPN, protocol)
            .accept(iroh_gossip::ALPN, gossip.clone())
            .spawn();
        Ok(Node {
            endpoint,
            gossip,
            router,
            addresses,
            journals,
            lives: Vec::new(),
            blocks,
        })
    }

    /// The node's one block list, shared by every journal.
    pub fn blocks(&self) -> &Blocks {
        &self.blocks
    }

    pub fn is_blocked(&self, peer: &Peer) -> bool {
        self.blocks.is_blocked(peer, std::time::Instant::now())
    }

    /// Our node ID, which peers use to reach us.
    pub fn id(&self) -> Peer {
        *self.endpoint.id().as_bytes()
    }

    /// Addresses others on this machine or LAN can reach us at.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        self.endpoint.addr().ip_addrs().copied().collect()
    }

    /// The local ports we listen on.
    pub fn ports(&self) -> Vec<u16> {
        let mut ports: Vec<u16> = self
            .endpoint
            .bound_sockets()
            .iter()
            .map(SocketAddr::port)
            .collect();
        ports.sort();
        ports.dedup();
        ports
    }

    /// Remember where a peer is, if we were told.
    pub fn learn(&self, peer: &PeerAddr) -> Result<(), NodeError> {
        if peer.addr.is_some() {
            self.addresses.add_endpoint_info(endpoint_addr(peer)?);
        }
        Ok(())
    }

    /// Serve this journal and keep it up to date with these peers.
    pub async fn serve(
        &mut self,
        local: Shared,
        peers: &[PeerAddr],
        config: LiveConfig,
    ) -> Result<(), NodeError> {
        for peer in peers {
            self.learn(peer)?;
        }
        let journal = local
            .lock()
            .map_err(|_| NodeError::Net(NetError::Poisoned))?
            .store
            .id();
        self.journals.add(local.clone())?;
        let ids: Vec<Peer> = peers.iter().map(|p| p.id).collect();
        let blocks = self.blocks.clone();
        let live = Live::start(
            self.endpoint.clone(),
            &self.gossip,
            local,
            &ids,
            config,
            blocks,
        );
        let live = live.await?;
        self.lives.push((journal, live));
        Ok(())
    }

    /// Stop serving this journal and stop its live sync.
    pub fn unserve(&mut self, journal: &Id) -> Result<(), NodeError> {
        self.journals.remove(journal)?;
        self.lives.retain(|(id, _)| id != journal);
        Ok(())
    }

    /// Sync this journal with its peers at once, not at the next timer.
    pub fn sync_soon(&self, journal: &Id) {
        for (id, live) in &self.lives {
            if id == journal {
                live.sync_soon();
            }
        }
    }

    /// A handle that does `sync_soon` for this journal, if it is served.
    pub fn sync_soon_handle(&self, journal: &Id) -> Option<SyncSoon> {
        self.lives
            .iter()
            .find(|(id, _)| id == journal)
            .map(|(_, live)| live.sync_soon_handle())
    }

    /// Tell this journal's peers about entries we just wrote (SPEC §14.4).
    pub fn announce(&self, journal: &Id, ids: &[Id]) {
        if let Some(announcer) = self.announcer(journal) {
            announcer.send(ids);
        }
    }

    /// A handle that does `announce` for this journal. None if it isn't
    /// served, or is private and so has no gossip topic.
    pub fn announcer(&self, journal: &Id) -> Option<Announcer> {
        self.lives
            .iter()
            .find(|(id, _)| id == journal)
            .and_then(|(_, live)| live.announcer())
    }

    /// Sync one journal with one peer, once.
    pub async fn sync_once(&self, local: &Shared, peer: &PeerAddr) -> Result<Ending, NodeError> {
        self.learn(peer)?;
        Ok(sync_with(&self.endpoint, endpoint_addr(peer)?, local).await?)
    }

    /// Fetch the start of a journal we are joining (SPEC §6.6).
    pub async fn fetch_start(
        &self,
        peer: &PeerAddr,
        journal: Id,
        login: &JoinLogin,
    ) -> Result<Start, NodeError> {
        self.learn(peer)?;
        Ok(fetch_start(&self.endpoint, endpoint_addr(peer)?, journal, login).await?)
    }

    /// Stop serving and close connections politely.
    pub async fn close(self) {
        drop(self.lives);
        let _ = self.router.shutdown().await;
        self.endpoint.close().await;
    }
}

/// A peer as iroh dials it: the node ID, plus the address if we have one.
fn endpoint_addr(peer: &PeerAddr) -> Result<EndpointAddr, NodeError> {
    let id = EndpointId::from_bytes(&peer.id).map_err(|_| NodeError::BadNodeId)?;
    Ok(match peer.addr {
        Some(addr) => EndpointAddr::new(id).with_ip_addr(addr),
        None => EndpointAddr::new(id),
    })
}
