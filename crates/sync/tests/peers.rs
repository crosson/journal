// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The peers we keep per journal (SPEC §14.2).

use journal_sync::peers::{KnownPeer, KnownPeers, MAX_KNOWN};

fn peer(n: u8) -> [u8; 32] {
    [n; 32]
}

#[test]
fn a_full_list_keeps_peers_it_reached() {
    let mut known = KnownPeers::new();
    for n in 0..MAX_KNOWN as u8 {
        assert!(known.add(peer(n), None));
    }
    assert!(!known.add(peer(200), None), "no room: everyone answered");
    assert_eq!(known.ids().len(), MAX_KNOWN);
    assert!(known.add(peer(3), None), "one we know is fine");
}

#[test]
fn a_new_peer_replaces_the_one_that_missed_most() {
    let mut known = KnownPeers::new();
    for n in 0..MAX_KNOWN as u8 {
        known.add(peer(n), None);
    }
    known.missed(&peer(5));
    known.missed(&peer(9));
    known.missed(&peer(9));
    assert!(known.add(peer(200), None));
    assert!(!known.ids().contains(&peer(9)), "the most missed goes");
    assert!(known.ids().contains(&peer(5)));
    assert!(known.add(peer(201), None));
    assert!(!known.ids().contains(&peer(5)));
    assert!(!known.add(peer(202), None), "now everyone left answered");
}

#[test]
fn a_peer_we_cant_reach_is_never_forgotten() {
    let mut known = KnownPeers::new();
    known.add(peer(1), None);
    for n in 1..=200u8 {
        assert_eq!(known.missed(&peer(1)), n);
    }
    assert_eq!(
        known.ids(),
        vec![peer(1)],
        "an asleep laptop must be found again"
    );
    known.reached(&peer(1));
    assert_eq!(known.all()[0].misses, 0, "a success resets the count");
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
        misses: 50,
    });
    assert_eq!(known.ids(), vec![peer(1), peer(2)], "nobody is dropped");
    assert_eq!(known.all()[1].misses, 50);
    assert_eq!(known.missed(&peer(1)), 3);
}
