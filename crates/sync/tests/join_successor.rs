// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Fetching a successor's snapshot while joining it (SPEC §6.6, §7.3).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use std::sync::{Arc, Mutex};

use common::journal::*;
use iroh::Endpoint;
use iroh::endpoint::presets;
use iroh::protocol::Router;
use journal_core::Id;
use journal_core::journal::{PostRights, SnapshotPart};
use journal_sync::blocks::Blocks;
use journal_sync::join::{JoinLogin, Start, fetch_start};
use journal_sync::net::{ALPN, Journals, NetError, Shared, SyncProtocol};
use journal_sync::session::Me;
use peers::*;

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap()
}

/// Vol. 2 carries Vol. 1's topic and post, in a snapshot of two parts.
/// Returns Vol. 2 and the topic.
fn vol2() -> (Journal, Id) {
    let mut vol1 = Journal::without_probation();
    let topic = vol1.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let post = vol1.add(ALICE, &new_post(topic), &[topic]);
    let part = |carried: Vec<Id>| SnapshotPart {
        part: 0,
        of: 0,
        mods: Vec::new(),
        members: Vec::new(),
        pinned: Vec::new(),
        carried,
    };
    let parts = vec![part(vec![topic]), part(vec![post])];
    let vol2 = vol1.successor(ALICE, &[ALICE.id()], &[post], parts);
    (vol2, topic)
}

/// Dave, who was never in Vol. 1, joins with this snapshot from the link.
async fn join(journal: &Journal, snapshot: Option<Id>) -> Result<Start, NetError> {
    let dir = tempfile::tempdir().unwrap();
    let local = successor_peer(journal, &EVERYONE, dir.path());
    let server = endpoint().await;
    let shared: Shared = Arc::new(Mutex::new(local));
    let _router = Router::builder(server.clone())
        .accept(
            ALPN,
            SyncProtocol::new(
                server.clone(),
                Journals::one(shared).unwrap(),
                Blocks::new(),
            ),
        )
        .spawn();
    let login = JoinLogin {
        me: Some(Me {
            identity: DAVE.id(),
            device: DAVE.device(0),
        }),
        log: DAVE.log(),
        admit: None,
        needs_history: true,
        snapshot,
    };
    let client = endpoint().await;
    fetch_start(&client, server.addr(), journal.id(), &login).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_joiner_gets_the_whole_snapshot_from_its_last_part() {
    let (vol2, _) = vol2();
    let start = join(&vol2, Some(vol2.snapshot_end())).await.unwrap();
    let ids: Vec<Id> = start.snapshot.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec![vol2.entries[1].id, vol2.entries[2].id]);
    assert!(start.history.is_none(), "no old history");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_must_name_the_snapshot() {
    let (vol2, _) = vol2();
    assert!(matches!(
        join(&vol2, None).await,
        Err(NetError::BadStart(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn something_that_is_not_a_part_is_refused() {
    let (vol2, topic) = vol2();
    let result = join(&vol2, Some(topic)).await;
    assert!(matches!(
        result,
        Err(NetError::BadStart("not a part of this snapshot"))
    ));
}
