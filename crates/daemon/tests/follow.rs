// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Following a public journal with no identity (SPEC §3).

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, TransportAddr};
use journal_core::{Id, Seed, SignedEnvelope};
use journal_daemon::blocked_nodes;
use journal_daemon::journals::{self, folder_for};
use journal_daemon::links::{Link, read_link, share_link};
use journal_daemon::node_key::node_key;
use journal_daemon::peer::Via;
use journal_daemon::server::{Server, start_node};
use journal_daemon::unreached::LONGEST_WAIT;
use journal_daemon::write::writer_for;
use journal_daemon::{DaemonError, Home, Network, PeerAddr, content, found, node_id, read};
use journal_store::IdentityStore;
use journal_sync::net::ALPN;
use journal_sync::wire::{Message, encode_frame};

fn home(dir: &Path) -> Home {
    let home = Home::at(dir.to_path_buf());
    home.make_folders().unwrap();
    home
}

async fn start(home: &Home) -> Server {
    let server = Server::start(home, Network::Lan { port: 0 }).await.unwrap();
    assert!(server.problems.is_empty(), "{:?}", server.problems);
    server
}

fn via(server: &Server) -> Option<Via> {
    let addr = server
        .node()
        .addresses()
        .into_iter()
        .find(SocketAddr::is_ipv4);
    Some(Via::Peer(PeerAddr {
        id: server.node().id(),
        addr,
    }))
}

/// A founder's journal, with a topic and a post.
fn founded(home: &Home, private: bool) -> Id {
    let plan = found::Plan {
        name: "Club".to_string(),
        description: String::new(),
        template: found::Template::Classic,
        private,
        admission: journal_core::journal::Admission::Invite,
        probation: found::Probation::Standard,
    };
    let open = found::found(home, &Seed::from_bytes([7; 32]), &plan).unwrap();
    open.store.id()
}

fn link_to(server: &Server, id: &Id) -> Link {
    let local = server.journal(id).unwrap();
    let local = local.lock().unwrap();
    read_link(&share_link(&local.store, &server.node().id())).unwrap()
}

fn entries(server: &Server, id: &Id) -> usize {
    let local = server.journal(id).unwrap();
    let local = local.lock().unwrap();
    local.store.placed().len()
}

/// Wait until `b` holds as many entries as `a`.
async fn catch_up(a: &Server, b: &Server, id: &Id) {
    for _ in 0..200 {
        if entries(a, id) == entries(b, id) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never caught up: {} and {}", entries(a, id), entries(b, id));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_follower_reads_and_shares_but_cannot_write() {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, false);
    let alice = start(&alice_home).await;
    let gate_home = home(&dir.path().join("gate"));
    let mut gate = start(&gate_home).await;
    let link = link_to(&alice, &id);
    gate.follow(&gate_home, &link, via(&alice)).await.unwrap();
    catch_up(&alice, &gate, &id).await;
    gate.follow(&gate_home, &link, None).await.unwrap();

    // A post made later gets there too.
    {
        let local = alice.journal(&id).unwrap();
        let mut local = local.lock().unwrap();
        let topic = read::topics(&local.store).unwrap()[0].id;
        let mut writer = writer_for(&mut local).unwrap();
        content::post(&mut writer, &topic, "Hello", "Words", &[]).unwrap();
    }
    alice.journal(&id).unwrap();
    alice
        .node()
        .sync_once(&alice.journal(&id).unwrap(), &peer_of(&gate))
        .await
        .unwrap();
    catch_up(&alice, &gate, &id).await;

    // No key, no membership, no way to sign.
    {
        let local = gate.journal(&id).unwrap();
        let mut local = local.lock().unwrap();
        assert!(local.me.is_none());
        assert_eq!(read::members(&local.store).len(), 1, "only the founder");
        assert!(matches!(
            writer_for(&mut local),
            Err(DaemonError::NoIdentity)
        ));
    }
    assert_eq!(fs::read_dir(gate_home.me_dir()).unwrap().count(), 0);
    assert!(!folder_for(&gate_home, &id).join("me").exists());

    // Another follower can get it from the first.
    let other_home = home(&dir.path().join("other"));
    let mut other = start(&other_home).await;
    other.follow(&other_home, &link, via(&gate)).await.unwrap();
    catch_up(&alice, &other, &id).await;

    // It opens again after a restart.
    gate.close(&gate_home).await.unwrap();
    let again = start(&gate_home).await;
    assert_eq!(entries(&again, &id), entries(&alice, &id));
    again.close(&gate_home).await.unwrap();
    other.close(&other_home).await.unwrap();
    alice.close(&alice_home).await.unwrap();
}

fn peer_of(server: &Server) -> PeerAddr {
    match via(server) {
        Some(Via::Peer(peer)) => peer,
        _ => panic!("no address"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_journal_turns_a_follower_away() {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, true);
    let alice = start(&alice_home).await;
    let gate_home = home(&dir.path().join("gate"));
    let mut gate = start(&gate_home).await;

    let link = link_to(&alice, &id);
    let error = gate
        .follow(&gate_home, &link, via(&alice))
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "the peer won't share this journal with us"
    );
    assert!(gate.journal(&id).is_none());
    assert!(!folder_for(&gate_home, &id).exists());
    gate.close(&gate_home).await.unwrap();
    alice.close(&alice_home).await.unwrap();
}

/// A member gone bad: hands over a journal without asking for a login.
#[derive(Debug, Clone)]
struct Rogue {
    genesis: SignedEnvelope,
    body: Vec<u8>,
    log: Vec<SignedEnvelope>,
}

impl ProtocolHandler for Rogue {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        if let Ok((mut send, _recv)) = connection.accept_bi().await {
            let founder = self.genesis.envelope.author.unwrap();
            let messages = [
                Message::Hello { versions: vec![1] },
                Message::Subscribed,
                Message::Entries {
                    envelopes: vec![self.genesis.to_bytes()],
                },
                Message::Bodies {
                    bodies: vec![self.body.clone()],
                },
                Message::Log {
                    identity: founder,
                    entries: self.log.iter().map(|e| e.to_bytes()).collect(),
                    profile: None,
                },
            ];
            for message in &messages {
                let _ = send.write_all(&encode_frame(message).unwrap()).await;
            }
            connection.closed().await;
        }
        Ok(())
    }
}

/// What following it from a rogue peer gives, whether anything was saved,
/// and whether it was kept to try again.
async fn follow_from_rogue(private: bool) -> (Result<(), DaemonError>, bool, bool) {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, private);
    let open = journals::open(&alice_home, "Club").unwrap();
    let genesis = open.store.placed().iter().find(|e| e.id == id).unwrap();
    let hash = genesis.envelope.body_hash.unwrap();
    let logs = IdentityStore::open(&alice_home.identities_dir()).unwrap();
    let rogue = Rogue {
        genesis: genesis.clone(),
        body: open.store.body(&hash).unwrap().unwrap(),
        log: logs.entries(&open.me.id).unwrap(),
    };
    let endpoint = Endpoint::builder(presets::Minimal)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let _router = Router::builder(endpoint.clone())
        .accept(ALPN, rogue)
        .spawn();
    let addr = endpoint.addr().addrs.iter().find_map(|a| match a {
        TransportAddr::Ip(ip) if ip.is_ipv4() => Some(*ip),
        _ => None,
    });
    let peer = PeerAddr {
        id: *endpoint.id().as_bytes(),
        addr,
    };
    let link = Link {
        journal: id,
        secret: None,
        peers: vec![peer.id],
        entry: None,
        from: None,
        snapshot: None,
    };
    let gate_home = home(&dir.path().join("gate"));
    let mut gate = start(&gate_home).await;
    let result = gate.follow(&gate_home, &link, Some(Via::Peer(peer))).await;
    let left = folder_for(&gate_home, &id).exists();
    let kept = !gate.unreached().is_empty();
    (result, left, kept)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_journal_from_a_rogue_member_is_refused() {
    let (result, left, kept) = follow_from_rogue(true).await;
    assert!(
        matches!(result, Err(DaemonError::PrivateJournal)),
        "{result:?}"
    );
    assert!(!left, "nothing saved");
    assert!(!kept, "waiting won't make it public");
}

/// The rogue's start is good enough for a public journal, so the test
/// above fails only because it is private. The sync after it goes wrong.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_first_sync_leaves_nothing() {
    let (result, left, _) = follow_from_rogue(false).await;
    assert!(matches!(result, Err(DaemonError::Network(_))), "{result:?}");
    assert!(!left, "nothing saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_journal_marked_as_followed_does_not_open() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let id = founded(&home, true);
    fs::write(folder_for(&home, &id).join("follow"), "").unwrap();
    let server = Server::start(&home, Network::Lan { port: 0 })
        .await
        .unwrap();
    assert!(server.journal(&id).is_none());
    assert_eq!(server.problems.len(), 1);
    server.close(&home).await.unwrap();
}

/// A free UDP port on this machine, for a node that starts later.
fn free_port() -> u16 {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.local_addr().unwrap().port()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_comes_online_late_is_still_followed() {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, false);
    let alice_node = node_id(&node_key(&alice_home).unwrap());
    let port = free_port();
    let alice_at = PeerAddr {
        id: alice_node,
        addr: Some(SocketAddr::from(([127, 0, 0, 1], port))),
    };
    let link = Link {
        journal: id,
        secret: None,
        peers: vec![alice_node],
        entry: None,
        from: None,
        snapshot: None,
    };
    let gate_home = home(&dir.path().join("gate"));
    let mut gate = start(&gate_home).await;

    // Alice is offline: the follow fails, and is kept to try again.
    let first = gate
        .follow(&gate_home, &link, Some(Via::Peer(alice_at)))
        .await;
    assert!(matches!(first, Err(DaemonError::Network(_))), "{first:?}");
    assert_eq!(gate.unreached().len(), 1);
    assert!(gate.journal(&id).is_none());

    // Not before its wait is over.
    assert!(
        gate.retry_follows(&gate_home, Instant::now())
            .await
            .is_empty()
    );

    let alice = Server::start(&alice_home, Network::Lan { port })
        .await
        .unwrap();
    let later = Instant::now() + LONGEST_WAIT;
    let reached = gate.retry_follows(&gate_home, later).await;
    assert_eq!(reached, vec![id]);
    assert!(gate.unreached().is_empty());
    catch_up(&alice, &gate, &id).await;
    gate.close(&gate_home).await.unwrap();
    alice.close(&alice_home).await.unwrap();
}

/// A private journal's peer says the same as one that doesn't hold the
/// journal yet, like a seed still fetching it. So it is asked again later.
#[tokio::test(flavor = "multi_thread")]
async fn a_peer_that_wont_share_is_asked_again_later() {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, true);
    let alice = start(&alice_home).await;
    let gate_home = home(&dir.path().join("gate"));
    let mut gate = start(&gate_home).await;
    let link = link_to(&alice, &id);
    let went = gate.follow(&gate_home, &link, via(&alice)).await;
    assert!(matches!(went, Err(DaemonError::Network(_))), "{went:?}");
    assert_eq!(gate.unreached().len(), 1);
    assert!(!folder_for(&gate_home, &id).exists());
    gate.close(&gate_home).await.unwrap();
    alice.close(&alice_home).await.unwrap();
}

/// A node you blocked by hand stays blocked after a restart, and a follow
/// won't use it.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_blocked_by_hand_is_not_used() {
    let dir = tempfile::tempdir().unwrap();
    let alice_home = home(&dir.path().join("alice"));
    let id = founded(&alice_home, false);
    let alice = start(&alice_home).await;
    let gate_home = home(&dir.path().join("gate"));
    blocked_nodes::save(&gate_home, &[alice.node().id()].into()).unwrap();
    let mut gate = start(&gate_home).await;
    assert!(gate.node().is_blocked(&alice.node().id()));
    let link = link_to(&alice, &id);
    let error = gate
        .follow(&gate_home, &link, via(&alice))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("blocked"), "{error}");
    assert!(gate.journal(&id).is_none());
}

/// Tools that start a bare node, like the CLI, get your blocks too.
#[tokio::test(flavor = "multi_thread")]
async fn a_bare_node_knows_your_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let gate_home = home(&dir.path().join("gate"));
    let blocked = [7; 32];
    blocked_nodes::save(&gate_home, &[blocked].into()).unwrap();
    let node = start_node(&gate_home, Network::Lan { port: 0 })
        .await
        .unwrap();
    assert!(node.is_blocked(&blocked));
    node.close().await;
}
