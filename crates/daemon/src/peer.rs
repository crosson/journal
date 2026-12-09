//! Peers as typed: a node ID in hex, maybe with `@IP:PORT`.

use std::net::SocketAddr;

use crate::error::DaemonError;
use crate::hex::{from_typed_hex, to_hex};
use crate::node::PeerAddr;

pub fn parse_peer(text: &str) -> Result<PeerAddr, DaemonError> {
    let bad = || DaemonError::BadPeer(text.to_string());
    let (id_text, addr_text) = match text.split_once('@') {
        Some((id, addr)) => (id, Some(addr)),
        None => (text, None),
    };
    let id: [u8; 32] = from_typed_hex(id_text)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(bad)?;
    let addr = match addr_text {
        Some(addr) => Some(addr.parse().map_err(|_| bad())?),
        None => None,
    };
    Ok(PeerAddr { id, addr })
}

/// Where `join --via` should look: a whole peer, or only an address for
/// the node the link names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Peer(PeerAddr),
    Address(SocketAddr),
}

pub fn parse_via(text: &str) -> Result<Via, DaemonError> {
    match text.parse::<SocketAddr>() {
        Ok(addr) => Ok(Via::Address(addr)),
        Err(_) => parse_peer(text).map(Via::Peer),
    }
}

pub fn peer_text(peer: &PeerAddr) -> String {
    match peer.addr {
        Some(addr) => format!("{}@{addr}", to_hex(&peer.id)),
        None => to_hex(&peer.id),
    }
}
