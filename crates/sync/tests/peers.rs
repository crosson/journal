// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The peers we keep per journal (SPEC §14.2).

use journal_sync::peers::{KnownPeer, KnownPeers, MAX_KNOWN, MAX_MISSES};

fn peer(n: u8) -> [u8; 32] {
    [n; 32]
}

#[test]
fn a_full_list_keeps_who_it_has() {
    let mut known = KnownPeers::new();
    for n in 0..MAX_KNOWN as u8 {
        assert!(known.add(peer(n), None));
    }
    assert!(!known.add(peer(200), None), "no room");
    assert_eq!(known.ids().len(), MAX_KNOWN);
    assert!(known.add(peer(3), None), "one we know is fine");
}

#[test]
fn a_peer_we_keep_missing_is_forgotten() {
    let mut known = KnownPeers::new();
    known.add(peer(1), None);
    for _ in 1..MAX_MISSES {
        known.missed(&peer(1));
    }
    known.reached(&peer(1));
    for _ in 1..MAX_MISSES {
        known.missed(&peer(1));
    }
    assert_eq!(known.ids(), vec![peer(1)], "a success resets the count");
    known.missed(&peer(1));
    assert!(known.ids().is_empty());
    assert!(known.add(peer(9), None), "its slot is free again");
}

#[test]
fn a_new_address_replaces_the_old_one() {
    let mut known = KnownPeers::new();
    let old = "10.0.0.1:1".parse().unwrap();
    let new = "10.0.0.2:2".parse().unwrap();
    known.add(peer(1), Some(old));
    known.add(peer(1), None);
    assert_eq!(
        known.all()[0].addr,
        Some(old),
        "no address keeps the old one"
    );
    known.add(peer(1), Some(new));
    assert_eq!(known.all()[0].addr, Some(new));
}

#[test]
fn restored_peers_keep_their_misses() {
    let mut known = KnownPeers::new();
    known.restore(KnownPeer {
        id: peer(1),
        addr: None,
        misses: 2,
    });
    known.restore(KnownPeer {
        id: peer(2),
        addr: None,
        misses: MAX_MISSES,
    });
    assert_eq!(known.ids(), vec![peer(1)]);
    known.missed(&peer(1));
    assert!(known.ids().is_empty());
}
