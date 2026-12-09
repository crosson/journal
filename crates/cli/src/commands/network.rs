//! Syncing over the network: `serve` and `sync`.

use std::collections::BTreeMap;
use std::io::Write;
use std::time::Duration;

use journal_core::Id;

use journal_daemon::delete_local::delete_local;
use journal_daemon::leave::{last_admin, leave_facts};
use journal_daemon::server::{Server, known_list, start_node};
use journal_daemon::write::write_as;
use journal_daemon::{Network, Node, PeerAddr};
use journal_sync::net::{Ending, Shared};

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
        Command::Leave {
            journal,
            delete_words,
            sure,
            lan,
        } => {
            let open = journals::open(home, &journal)?;
            if !sure {
                return explain_leave(&journal, &open, out);
            }
            runtime.block_on(leave(
                home,
                &journal,
                open,
                delete_words,
                network(lan, 0),
                out,
            ))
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
    let node = start(home, network).await?;
    let joined = join_online(home, &seed, link, via, &node, None).await;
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

/// The node, once the home is set up, with its blocks and limits.
async fn start(home: &Home, network: Network) -> Result<Node, CliError> {
    node_key(home)?;
    Ok(start_node(home, network).await?)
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
    Ok(journals::share(home, open, peers)?)
}

fn save_peers(home: &Home, local: &Shared) -> Result<(), CliError> {
    let local = local
        .lock()
        .map_err(|_| CliError::Network("a sync crashed".into()))?;
    Ok(known_peers::save(home, &local.store.id(), &local.peers)?)
}

async fn serve(home: &Home, network: Network, out: &mut impl Write) -> Result<(), CliError> {
    let server = Server::start(home, network).await?;
    writeln!(out, "node {}", to_hex(&server.node().id()))?;
    for addr in server.node().addresses() {
        writeln!(out, "address {addr}")?;
    }
    for problem in &server.problems {
        writeln!(out, "not serving {problem}")?;
    }
    for served in server.served() {
        writeln!(
            out,
            "serving {} ({} known peers)",
            served.name, served.peers
        )?;
    }
    writeln!(out, "press Ctrl-C to stop")?;
    out.flush()?;
    let stop = tokio::spawn(tokio::signal::ctrl_c());
    let mut seen = BTreeMap::new();
    while !stop.is_finished() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        // Nobody reading what we print is no reason to stop serving.
        let _ = print_syncs(&server, &mut seen, out);
    }
    server.close(home).await?;
    Ok(())
}

/// One line for each sync that ended well since we last looked, like
/// "synced Club with 2276a3…: 2 new entries".
fn print_syncs(
    server: &Server,
    seen: &mut BTreeMap<Id, u64>,
    out: &mut impl Write,
) -> Result<(), CliError> {
    for served in server.served() {
        let last = seen.entry(served.id).or_insert(0);
        let done = match served.local.lock() {
            Ok(local) => local.activity.done_after(*last),
            Err(_) => continue,
        };
        for sync in done {
            let peer: String = to_hex(&sync.peer).chars().take(6).collect();
            let words = match sync.new_entries {
                1 => "1 new entry".to_string(),
                n => format!("{n} new entries"),
            };
            writeln!(out, "synced {} with {peer}…: {words}", served.name)?;
            *last = sync.number;
        }
    }
    out.flush()?;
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
        known_list(&local)
    } else {
        typed.to_vec()
    };
    if peers.is_empty() {
        return Err(CliError::Usage(
            "no peers known for this journal yet; name one: sync PEER".to_string(),
        ));
    }
    let before = placed(&local);
    let node = start(home, network).await?;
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

/// What leaving does, before you say --sure.
fn explain_leave(journal: &str, open: &OpenJournal, out: &mut impl Write) -> Result<(), CliError> {
    writeln!(
        out,
        "Leaving {journal} is for good: everyone hears it, and coming back needs a new \
         invite. With --delete-my-words your posts and comments go too."
    )?;
    if last_admin(&open.store, &open.me.id) {
        writeln!(
            out,
            "You are its last admin: nobody could run it after you."
        )?;
    }
    writeln!(out, "To go ahead: journal {journal} leave --sure")?;
    Ok(())
}

/// Sign the leave, give it to a peer, then delete the journal here. If no
/// peer takes it, keep the journal, so the leave isn't lost.
async fn leave(
    home: &Home,
    journal: &str,
    mut open: OpenJournal,
    delete_words: bool,
    network: Network,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let id = open.store.id();
    let facts = leave_facts(&open.store, &open.me.id, delete_words);
    write_as(&mut open.writer(), &facts, None)?;
    writeln!(out, "Signed your leave.")?;
    let local = shared(home, open)?;
    let peers = known_list(&local);
    let node = start(home, network).await?;
    let mut told = 0;
    for peer in &peers {
        let result = node.sync_once(&local, peer).await;
        note(&local, peer, result.is_ok());
        if matches!(result, Ok(Ending::Finished)) {
            told += 1;
        }
    }
    node.close().await;
    save_peers(home, &local)?;
    drop(local);
    if told == 0 {
        writeln!(
            out,
            "No peer got it yet, so {journal} stays here. Sync it (journal {journal} sync \
             PEER), then: journal {journal} delete-local --sure"
        )?;
        return Ok(());
    }
    delete_local(home, &id)?;
    writeln!(
        out,
        "{told} peer(s) got it. Deleted {journal} from this computer."
    )?;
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
