// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Fetching the start of a journal to join it over the network (SPEC §6.6).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::sync::{Arc, Mutex};

use common::journal::*;
use iroh::endpoint::{Connection, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr};
use journal_core::SignedEnvelope;
use journal_core::journal::{Admission, PostRights, Visibility};
use journal_sync::blocks::Blocks;
use journal_sync::join::{JoinLogin, fetch_start};
use journal_sync::net::{ALPN, Journals, NetError, Shared, SyncProtocol};
use journal_sync::session::{Local, Me};
use journal_sync::wire::{Message, encode_frame};
use peers::*;

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap()
}

async fn server(local: Local) -> (Endpoint, Shared, Router) {
    let endpoint = endpoint().await;
    let shared: Shared = Arc::new(Mutex::new(local));
    let router = Router::builder(endpoint.clone())
        .accept(
            ALPN,
            SyncProtocol::new(
                endpoint.clone(),
                Journals::one(shared.clone()).unwrap(),
                Blocks::new(),
            ),
        )
        .spawn();
    (endpoint, shared, router)
}

/// A journal with an invite for Dave, and Dave's admit made with `secret`.
/// The admit is not in the journal: Dave makes it while joining.
fn with_invite(journal: Journal, secret: u8) -> (Journal, SignedEnvelope) {
    let mut journal = journal;
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let invite = journal.add(ALICE, &new_invite(1, 1), &[topic]);
    journal.add(
        DAVE,
        &admit_with(journal.id(), invite, secret, DAVE),
        &[invite],
    );
    let admit = journal.entries.pop().unwrap();
    (journal, admit)
}

fn private() -> Journal {
    let mut knobs = knobs();
    knobs.visibility = Visibility::Private;
    knobs.admission = Admission::Invite;
    Journal::with_knobs(knobs)
}

fn dave_login(admit: SignedEnvelope) -> JoinLogin {
    JoinLogin {
        me: Some(Me {
            identity: DAVE.id(),
            device: DAVE.device(0),
        }),
        log: DAVE.log(),
        admit: Some(admit),
        needs_history: true,
        snapshot: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_joiner_gets_the_start_of_a_public_journal() {
    let (journal, admit) = with_invite(Journal::new(), 1);
    let dir = tempfile::tempdir().unwrap();
    let (server_end, _, _router) =
        server(peer(&journal, &journal.entries[1..], &EVERYONE, dir.path())).await;
    let client = endpoint().await;
    let start = fetch_start(&client, server_end.addr(), journal.id(), &dave_login(admit))
        .await
        .unwrap();
    assert_eq!(start.genesis.id, journal.id());
    let hash = start.genesis.envelope.body_hash.unwrap();
    assert_eq!(journal.bodies[&hash], start.body);
    assert_eq!(start.founder_log, ALICE.log());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_member_logs_in_with_their_admit_and_gets_the_start() {
    let (journal, admit) = with_invite(private(), 1);
    let admit_id = admit.id;
    let dir = tempfile::tempdir().unwrap();
    let bob = run_by(
        peer(&journal, &journal.entries[1..], &EVERYONE, dir.path()),
        BOB,
    );
    let (server_end, bob, _router) = server(bob).await;
    let client = endpoint().await;
    let start = fetch_start(&client, server_end.addr(), journal.id(), &dave_login(admit))
        .await
        .unwrap();
    assert_eq!(start.genesis.id, journal.id());
    let placed = bob
        .lock()
        .unwrap()
        .store
        .placed()
        .iter()
        .any(|e| e.id == admit_id);
    assert!(placed, "Bob took Dave's admit");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_invite_secret_gets_nothing() {
    let (journal, admit) = with_invite(private(), 2);
    let dir = tempfile::tempdir().unwrap();
    let bob = run_by(
        peer(&journal, &journal.entries[1..], &EVERYONE, dir.path()),
        BOB,
    );
    let (server_end, _, _router) = server(bob).await;
    let client = endpoint().await;
    let result = fetch_start(&client, server_end.addr(), journal.id(), &dave_login(admit)).await;
    assert!(result.is_err());
}

/// Says hello and subscribed, then sends some other journal's genesis.
#[derive(Debug, Clone)]
struct Liar(SignedEnvelope);

impl ProtocolHandler for Liar {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        if let Ok((mut send, _recv)) = connection.accept_bi().await {
            let messages = [
                Message::Hello { versions: vec![1] },
                Message::Subscribed,
                Message::Entries {
                    envelopes: vec![self.0.to_bytes()],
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

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_sending_another_genesis_is_caught() {
    let (journal, admit) = with_invite(Journal::new(), 1);
    let other = Journal::with_admins(&[ALICE.id()], knobs());
    let liar = endpoint().await;
    let _router = Router::builder(liar.clone())
        .accept(ALPN, Liar(other.entries[0].clone()))
        .spawn();
    let client = endpoint().await;
    let addr: EndpointAddr = liar.addr();
    let result = fetch_start(&client, addr, journal.id(), &dave_login(admit)).await;
    assert!(
        matches!(result, Err(NetError::BadStart(_))),
        "{:?}",
        result.err()
    );
}

/// Challenges us, then answers with a signature that checks nothing.
#[derive(Debug, Clone)]
struct ForgedAnswer;

impl ProtocolHandler for ForgedAnswer {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        if let Ok((mut send, _recv)) = connection.accept_bi().await {
            let key = journal_core::SecretKey::from_bytes(&[9; 32]);
            let messages = [
                Message::Hello { versions: vec![1] },
                Message::Challenge { nonce: [1; 32] },
                Message::Auth {
                    nonce: [2; 32],
                    device: key.public_key(),
                    sig: journal_core::Signature::from_bytes(&[0; 64]).unwrap(),
                    identity: BOB.id(),
                    log: Vec::new(),
                    admit: None,
                },
                Message::Subscribed,
            ];
            for message in &messages {
                let _ = send.write_all(&encode_frame(message).unwrap()).await;
            }
            connection.closed().await;
        }
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forged_login_answer_is_caught() {
    let (journal, admit) = with_invite(private(), 1);
    let liar = endpoint().await;
    let _router = Router::builder(liar.clone())
        .accept(ALPN, ForgedAnswer)
        .spawn();
    let client = endpoint().await;
    let result = fetch_start(&client, liar.addr(), journal.id(), &dave_login(admit)).await;
    assert!(
        matches!(result, Err(NetError::BadStart(_))),
        "{:?}",
        result.err()
    );
}
