// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use journal_cli::peer::{parse_peer, peer_text};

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
