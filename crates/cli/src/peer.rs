//! Peers as typed: a node ID in hex, maybe with `@IP:PORT`.

use journal_daemon::PeerAddr;

use crate::error::CliError;
use crate::hex::{from_hex, to_hex};

pub fn parse_peer(text: &str) -> Result<PeerAddr, CliError> {
    let bad = || CliError::BadPeer(text.to_string());
    let (id_text, addr_text) = match text.split_once('@') {
        Some((id, addr)) => (id, Some(addr)),
        None => (text, None),
    };
    let id: [u8; 32] = from_hex(id_text)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(bad)?;
    let addr = match addr_text {
        Some(addr) => Some(addr.parse().map_err(|_| bad())?),
        None => None,
    };
    Ok(PeerAddr { id, addr })
}

pub fn peer_text(peer: &PeerAddr) -> String {
    match peer.addr {
        Some(addr) => format!("{}@{addr}", to_hex(&peer.id)),
        None => to_hex(&peer.id),
    }
}
