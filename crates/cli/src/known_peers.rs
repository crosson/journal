//! Each journal's known peers on disk: a `peers` file in its folder, one
//! per line as `NODE_ID[@IP:PORT] MISSES`.

use std::fs;

use journal_core::Id;
use journal_sync::peers::{KnownPeer, KnownPeers};

use crate::error::CliError;
use crate::peer::{parse_peer, peer_text};
use journal_daemon::Home;
use journal_daemon::journals::folder_for;

pub fn load(home: &Home, journal: &Id) -> Result<KnownPeers, CliError> {
    let path = folder_for(home, journal).join("peers");
    let mut known = KnownPeers::new();
    if !path.exists() {
        return Ok(known);
    }
    // A damaged line is skipped: these are hints, not data we must keep.
    for line in fs::read_to_string(&path)?.lines() {
        let mut parts = line.split_whitespace();
        let Some(Ok(peer)) = parts.next().map(parse_peer) else {
            continue;
        };
        let misses = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        known.restore(KnownPeer {
            id: peer.id,
            addr: peer.addr,
            misses,
        });
    }
    Ok(known)
}

pub fn save(home: &Home, journal: &Id, known: &KnownPeers) -> Result<(), CliError> {
    let mut text = String::new();
    for peer in known.all() {
        let addr = journal_daemon::PeerAddr {
            id: peer.id,
            addr: peer.addr,
        };
        text.push_str(&format!("{} {}\n", peer_text(&addr), peer.misses));
    }
    fs::write(folder_for(home, journal).join("peers"), text)?;
    Ok(())
}
