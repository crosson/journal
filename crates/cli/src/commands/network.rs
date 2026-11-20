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
use crate::hex::{digest_hex, to_hex};
use crate::home::Home;
use crate::journals::{self, OpenJournal};
use crate::node_key::node_key;
use crate::peer::{parse_peer, peer_text};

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
        _ => Ok(()),
    }
}

fn network(lan: bool, port: u16) -> Network {
    if lan {
        Network::Lan { port }
    } else {
        Network::Internet
    }
}

/// One journal, ready to share with sessions.
fn shared(home: &Home, open: OpenJournal) -> Result<Shared, CliError> {
    let local = Local {
        store: open.store,
        identity_store: IdentityStore::open(&home.identities_dir())?,
        identities: open.identities,
        me: Some(Me {
            identity: open.me.id,
            device: open.me.device,
        }),
    };
    Ok(Arc::new(Mutex::new(local)))
}

async fn serve(home: &Home, network: Network, out: &mut impl Write) -> Result<(), CliError> {
    let mut node = Node::start(node_key(home)?, network).await?;
    writeln!(out, "node {}", to_hex(&node.id()))?;
    for addr in node.addresses() {
        writeln!(out, "address {addr}")?;
    }
    for info in journals::list(home)? {
        let open = journals::open(home, &digest_hex(&info.id))?;
        node.serve(shared(home, open)?, &[], LiveConfig::default())
            .await?;
        writeln!(out, "serving {}", info.name)?;
    }
    writeln!(out, "press Ctrl-C to stop")?;
    out.flush()?;
    tokio::signal::ctrl_c().await?;
    node.close().await;
    Ok(())
}

async fn sync(
    home: &Home,
    open: OpenJournal,
    peers: &[PeerAddr],
    network: Network,
    out: &mut impl Write,
) -> Result<(), CliError> {
    if peers.is_empty() {
        return Err(CliError::Usage(
            "name at least one PEER to sync with".to_string(),
        ));
    }
    let local = shared(home, open)?;
    let before = placed(&local);
    let node = Node::start(node_key(home)?, network).await?;
    for peer in peers {
        let said = match node.sync_once(&local, peer).await {
            Ok(Ending::Finished) => "done".to_string(),
            Ok(Ending::Closed) => "they don't share this journal with us".to_string(),
            Err(error) => format!("failed: {error}"),
        };
        writeln!(out, "{}: {said}", peer_text(peer))?;
    }
    node.close().await;
    let after = placed(&local);
    writeln!(out, "{} new entries", after.saturating_sub(before))?;
    Ok(())
}

fn placed(local: &Shared) -> usize {
    local.lock().map_or(0, |l| l.store.placed().len())
}
