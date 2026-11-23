//! Syncing over the network: `serve` and `sync`.

use std::io::Write;
use std::sync::{Arc, Mutex};

use journal_daemon::{Network, Node, PeerAddr};
use journal_store::IdentityStore;
use journal_sync::live::LiveConfig;
use journal_sync::net::{Ending, Shared};
use journal_sync::session::{Local, Me};

use crate::args::Command;
use crate::error::CliError;
use crate::known_peers;
use crate::net_join::join_online;
use crate::node_key::node_key;
use crate::peer::{Via, parse_peer, parse_via, peer_text};
use journal_daemon::Home;
use journal_daemon::hex::{digest_hex, to_hex};
use journal_daemon::journals::{self, OpenJournal};

pub fn run_network(home: &Home, command: Command, out: &mut impl Write) -> Result<(), CliError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    match command {
        Command::Serve { lan, port } => runtime.block_on(serve(home, network(lan, port), out)),
        Command::Sync {
            journal,
            peers,
            lan,
        } => {
            let peers: Vec<PeerAddr> = peers
                .iter()
                .map(|p| parse_peer(p))
                .collect::<Result<_, _>>()?;
            let open = journals::open(home, &journal)?;
            runtime.block_on(sync(home, open, &peers, network(lan, 0), out))
        }
        Command::JoinOnline { link, via, lan } => {
            let via = via.map(|p| parse_via(&p)).transpose()?;
            runtime.block_on(join(home, &link, via, network(lan, 0), out))
        }
        _ => Ok(()),
    }
}

async fn join(
    home: &Home,
    link: &str,
    via: Option<Via>,
    network: Network,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let seed = crate::seed_file::read_seed(home)?;
    let node = Node::start(node_key(home)?, network).await?;
    let joined = join_online(home, &seed, link, via, &node).await;
    node.close().await;
    let joined = joined?;
    writeln!(out, "Joined {}", digest_hex(&joined.journal))?;
    writeln!(out, "You are identity {} in it.", joined.branch)?;
    writeln!(out, "{} entries so far.", joined.entries)?;
    if !joined.member {
        writeln!(out, "Your admit hasn't counted yet; sync again later.")?;
    }
    Ok(())
}

fn network(lan: bool, port: u16) -> Network {
    if lan {
        Network::Lan { port }
    } else {
        Network::Internet
    }
}

/// One journal, with the peers we know for it, ready for sessions.
fn shared(home: &Home, open: OpenJournal) -> Result<Shared, CliError> {
    let peers = known_peers::load(home, &open.store.id())?;
    let local = Local {
        store: open.store,
        identity_store: IdentityStore::open(&home.identities_dir())?,
        identities: open.identities,
        me: Some(Me {
            identity: open.me.id,
            device: open.me.device,
        }),
        peers,
    };
    Ok(Arc::new(Mutex::new(local)))
}

/// The peers a journal knows, as the node dials them.
fn known(local: &Shared) -> Vec<PeerAddr> {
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

fn save_peers(home: &Home, local: &Shared) -> Result<(), CliError> {
    let local = local
        .lock()
        .map_err(|_| CliError::Network("a sync crashed".into()))?;
    known_peers::save(home, &local.store.id(), &local.peers)
}

async fn serve(home: &Home, network: Network, out: &mut impl Write) -> Result<(), CliError> {
    let mut node = Node::start(node_key(home)?, network).await?;
    writeln!(out, "node {}", to_hex(&node.id()))?;
    for addr in node.addresses() {
        writeln!(out, "address {addr}")?;
    }
    let mut serving = Vec::new();
    for info in journals::list(home)? {
        let local = shared(home, journals::open(home, &digest_hex(&info.id))?)?;
        let peers = known(&local);
        node.serve(local.clone(), &peers, LiveConfig::default())
            .await?;
        writeln!(out, "serving {} ({} known peers)", info.name, peers.len())?;
        serving.push(local);
    }
    writeln!(out, "press Ctrl-C to stop")?;
    out.flush()?;
    tokio::signal::ctrl_c().await?;
    node.close().await;
    for local in &serving {
        save_peers(home, local)?;
    }
    Ok(())
}

async fn sync(
    home: &Home,
    open: OpenJournal,
    typed: &[PeerAddr],
    network: Network,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let local = shared(home, open)?;
    let peers = if typed.is_empty() {
        known(&local)
    } else {
        typed.to_vec()
    };
    if peers.is_empty() {
        return Err(CliError::Usage(
            "no peers known for this journal yet; name one: sync PEER".to_string(),
        ));
    }
    let before = placed(&local);
    let node = Node::start(node_key(home)?, network).await?;
    for peer in &peers {
        let result = node.sync_once(&local, peer).await;
        note(&local, peer, result.is_ok());
        let said = match result {
            Ok(Ending::Finished) => "done".to_string(),
            Ok(Ending::Closed) => "they don't share this journal with us".to_string(),
            Err(error) => format!("failed: {error}"),
        };
        writeln!(out, "{}: {said}", peer_text(peer))?;
    }
    node.close().await;
    save_peers(home, &local)?;
    let after = placed(&local);
    writeln!(out, "{} new entries", after.saturating_sub(before))?;
    Ok(())
}

/// Remember how it went with this peer: reached ones keep their address.
fn note(local: &Shared, peer: &PeerAddr, reached: bool) {
    if let Ok(mut local) = local.lock() {
        if reached {
            local.peers.add(peer.id, peer.addr);
            local.peers.reached(&peer.id);
        } else {
            local.peers.missed(&peer.id);
        }
    }
}

fn placed(local: &Shared) -> usize {
    local.lock().map_or(0, |l| l.store.placed().len())
}
