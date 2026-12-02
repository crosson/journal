//! Following a public journal: reading and syncing it without joining, with
//! no identity and no keys (SPEC §3, §6.6). Never a private one.
//!
//! An empty `follow` file in the journal's folder marks it.

use std::collections::BTreeSet;
use std::fs;
use std::sync::{Arc, Mutex};

use journal_core::journal::{JournalFacts, Visibility, read_journal_facts};
use journal_core::{Id, SignedEnvelope};
use journal_store::{IdentityStore, JournalStore, Laps};
use journal_sync::activity::Activity;
use journal_sync::join::{JoinLogin, Start};
use journal_sync::net::Shared;
use journal_sync::peers::KnownPeers;
use journal_sync::session::Local;

use crate::error::DaemonError;
use crate::home::Home;
use crate::journals::folder_for;
use crate::known_peers;
use crate::links::Link;
use crate::net_join::{
    FirstSync, fetch_from_any, first_sync, journal_name, peers_to_try, start_copy,
};
use crate::node::{Node, PeerAddr};
use crate::peer::Via;

pub(crate) const MARK: &str = "follow";

/// Do we follow this journal, rather than being in it?
pub fn is_followed(home: &Home, id: &Id) -> bool {
    folder_for(home, id).join(MARK).exists()
}

/// Fetch a public journal from the link's peers and `via`, and follow it
/// from now on. Any invite in the link is not used. Returns its name.
pub async fn follow_online(
    home: &Home,
    link: &Link,
    via: Option<Via>,
    node: &Node,
) -> Result<String, DaemonError> {
    let folder = folder_for(home, &link.journal);
    if folder.exists() {
        return Err(DaemonError::AlreadyHere);
    }
    let nobody = JoinLogin {
        me: None,
        log: Vec::new(),
        admit: None,
        needs_history: true,
        snapshot: link.snapshot,
    };
    let peers = peers_to_try(link, via);
    let (start, from) = fetch_from_any(node, &peers, link.journal, &nobody).await?;
    // A peer may hand over a private journal without asking us to log in.
    must_be_public(&start.genesis)?;
    let result = start_following(home, link, &start, from, node).await;
    if result.is_err() && folder.exists() {
        // Leave nothing half done, so trying again starts clean.
        fs::remove_dir_all(&folder)?;
    }
    result
}

fn must_be_public(genesis: &SignedEnvelope) -> Result<(), DaemonError> {
    match read_journal_facts(&genesis.envelope) {
        Ok(JournalFacts::Genesis { knobs, .. }) if knobs.visibility == Visibility::Public => Ok(()),
        _ => Err(DaemonError::PrivateJournal),
    }
}

async fn start_following(
    home: &Home,
    link: &Link,
    start: &Start,
    from: PeerAddr,
    node: &Node,
) -> Result<String, DaemonError> {
    let (store, identity_store, identities) = start_copy(home, link, start)?;
    let name = journal_name(&start.body);
    let folder = folder_for(home, &link.journal);
    fs::write(folder.join("name"), &name)?;
    // Saved before the sync: if we are stopped here, the next start goes on.
    let mut peers = KnownPeers::new();
    peers.add(from.id, from.addr);
    known_peers::save(home, &link.journal, &peers)?;
    fs::write(folder.join(MARK), "")?;
    let first = FirstSync {
        store,
        identity_store,
        identities,
        me: None,
    };
    first_sync(home, link, first, from, node, |_| true).await?;
    Ok(name)
}

/// Open a journal we follow, ready to share with sync. It has no identity
/// of ours, so nothing can be written and no login can be answered.
pub fn open_followed(
    home: &Home,
    id: &Id,
    peers: KnownPeers,
    laps: &mut Laps,
) -> Result<Shared, DaemonError> {
    let identity_store = IdentityStore::open(&home.identities_dir())?;
    let identities = identity_store.load_all()?;
    laps.lap("read identities");
    let folder = folder_for(home, id);
    let store = JournalStore::open_timed(&folder, id, &identities, &BTreeSet::new(), laps)?;
    if store.is_private() {
        return Err(DaemonError::PrivateJournal);
    }
    Ok(Arc::new(Mutex::new(Local {
        store,
        identity_store,
        identities,
        me: None,
        peers,
        activity: Activity::default(),
    })))
}
