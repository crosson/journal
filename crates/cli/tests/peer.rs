// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_cli::net_join::peers_to_try;
use journal_cli::peer::{Via, parse_peer, parse_via, peer_text};
use journal_cli::sharing::Link;
use journal_core::Id;

const ID: &str = "0101010101010101010101010101010101010101010101010101010101010101";

#[test]
fn a_node_id_alone_or_with_an_address() {
    let bare = parse_peer(ID).unwrap();
    assert_eq!(bare.id, [1; 32]);
    assert_eq!(bare.addr, None);
    let with = parse_peer(&format!("{ID}@192.168.1.5:4000")).unwrap();
    assert_eq!(with.addr, Some("192.168.1.5:4000".parse().unwrap()));
    assert_eq!(peer_text(&with), format!("{ID}@192.168.1.5:4000"));
    let v6 = parse_peer(&format!("{ID}@[fe80::1]:4000")).unwrap();
    assert!(v6.addr.unwrap().is_ipv6());
}

#[test]
fn bad_peers_are_refused() {
    for bad in [
        "",
        "0101",
        &ID[..63],
        &format!("{ID}00"),
        &format!("{}zz", &ID[..62]),
        &format!("{ID}@"),
        &format!("{ID}@192.168.1.5"),
        &format!("{ID}@nowhere:80"),
    ] {
        assert!(parse_peer(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn via_takes_an_address_alone_or_a_whole_peer() {
    let addr = "192.168.1.5:4000".parse().unwrap();
    assert_eq!(parse_via("192.168.1.5:4000").unwrap(), Via::Address(addr));
    assert_eq!(
        parse_via("[fe80::1]:4000").unwrap(),
        Via::Address("[fe80::1]:4000".parse().unwrap())
    );
    let whole = format!("{ID}@192.168.1.5:4000");
    assert_eq!(
        parse_via(&whole).unwrap(),
        Via::Peer(parse_peer(&whole).unwrap())
    );
    for bad in ["", "192.168.1.5", "nowhere:80", "0101"] {
        assert!(parse_via(bad).is_err(), "{bad:?}");
    }
}

fn link_naming(peers: &[[u8; 32]]) -> Link {
    Link {
        journal: Id::hash_of(b"club"),
        secret: None,
        peers: peers.to_vec(),
        entry: None,
        from: None,
        snapshot: None,
    }
}

#[test]
fn an_address_alone_goes_with_the_links_node() {
    let addr = "192.168.1.5:4000".parse().unwrap();
    let tried = peers_to_try(&link_naming(&[[1; 32]]), Some(Via::Address(addr)));
    assert_eq!(tried.len(), 1, "no second try without the address");
    assert_eq!(tried[0].id, [1; 32]);
    assert_eq!(tried[0].addr, Some(addr));
}

#[test]
fn a_whole_peer_comes_first_then_the_links_nodes() {
    let other = parse_peer(&format!("{}@10.0.0.1:1", "02".repeat(32))).unwrap();
    let tried = peers_to_try(&link_naming(&[[1; 32]]), Some(Via::Peer(other)));
    assert_eq!(tried, vec![other, parse_peer(ID).unwrap()]);
}

#[test]
fn an_address_with_a_link_naming_no_one_gives_no_peers() {
    let addr = "192.168.1.5:4000".parse().unwrap();
    assert!(peers_to_try(&link_naming(&[]), Some(Via::Address(addr))).is_empty());
}
