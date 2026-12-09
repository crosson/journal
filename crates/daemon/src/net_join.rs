//! Joining over the network (SPEC §6.6): sign our admit from the link alone,
//! fetch the journal's start from a peer (logging in with the admit if it
//! is private), start our copy, then sync the rest.

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{Node, PeerAddr};
use journal_core::body::Body;
use journal_core::cbor::Value;
use journal_core::journal::{Identities, InviteProof, JournalFacts};
use journal_core::registry::journal_words_key;
use journal_core::{Id, Seed, SignedEnvelope, invite_key};
use journal_store::{IdentityStore, JournalStore};
use journal_sync::activity::Activity;
use journal_sync::join::{JoinLogin, Start};
use journal_sync::net::{Ending, Shared};
use journal_sync::peers::KnownPeers;
use journal_sync::session::{Local, Me};

use crate::Home;
use crate::error::DaemonError;
use crate::fork_join::join_fork_online;
use crate::journals::{folder_for, my_ids};
use crate::known_peers;
use crate::links::{Link, read_link};
use crate::me::{self, MyIdentity};
use crate::peer::Via;
use crate::sign::{Draft, sign_draft};

/// How a network join went.
pub struct Joined {
    pub journal: Id,
    pub branch: u32,
    /// Our admit counts already: we are a member.
    pub member: bool,
    pub entries: usize,
}

/// Join with this link, from its peers and `via`. For a fork or new
/// volume, `parent_open` is the journal it came from if the caller already
/// has it open (the app does); otherwise it is opened here.
pub async fn join_online(
    home: &Home,
    seed: &Seed,
    link_text: &str,
    via: Option<Via>,
    node: &Node,
    parent_open: Option<Shared>,
) -> Result<Joined, DaemonError> {
    let link = read_link(link_text)?;
    if let (None, Some(parent)) = (link.secret, link.from) {
        return join_fork_online(home, &link, parent, parent_open, via, node).await;
    }
    let secret = link.secret.ok_or(DaemonError::NoInviteInLink)?;
    let entry = link.entry.ok_or(DaemonError::NoEntryInLink)?;
    let folder = folder_for(home, &link.journal);
    if folder.exists() {
        return Err(DaemonError::AlreadyHere);
    }
    let peers = peers_to_try(&link, via);
    let MyIdentity { branch, id, device } = me::new_identity(home, seed)?;
    let admit = sign_admit(&link.journal, &entry, &secret, &id, &device)?;
    let identity_store = IdentityStore::open(&home.identities_dir())?;
    let login = JoinLogin {
        me: Some(Me {
            identity: id,
            device,
        }),
        log: identity_store.entries(&id)?,
        admit: Some(admit),
        needs_history: true,
        snapshot: link.snapshot,
    };
    let (start, from) = fetch_from_any(node, &peers, link.journal, &login).await?;
    let result = start_and_sync(home, &link, branch, login, start, from, node).await;
    if result.is_err() && folder.exists() {
        // Leave nothing half joined, so trying again starts clean.
        fs::remove_dir_all(&folder)?;
    }
    result
}

/// `via` first, then the link's peers. An address alone goes with the
/// link's peers: the node there must prove it is one of them.
pub fn peers_to_try(link: &Link, via: Option<Via>) -> Vec<PeerAddr> {
    let mut peers: Vec<PeerAddr> = match via {
        Some(Via::Peer(peer)) => vec![peer],
        Some(Via::Address(addr)) => link
            .peers
            .iter()
            .map(|id| PeerAddr {
                id: *id,
                addr: Some(addr),
            })
            .collect(),
        None => Vec::new(),
    };
    for id in &link.peers {
        if !peers.iter().any(|p| p.id == *id) {
            peers.push(PeerAddr {
                id: *id,
                addr: None,
            });
        }
    }
    peers
}

/// Our admit, from the link alone: the invite entry is its parent.
fn sign_admit(
    journal: &Id,
    invite: &Id,
    secret: &[u8; 32],
    me: &Id,
    device: &journal_core::SecretKey,
) -> Result<SignedEnvelope, DaemonError> {
    let sig = invite_key(secret).sign_invite(journal, me);
    let facts = JournalFacts::MemberAdmit {
        invite: Some(InviteProof {
            invite: *invite,
            sig,
        }),
    };
    let draft = Draft {
        log: Some(*journal),
        author: Some(*me),
        entry_type: facts.entry_type().to_string(),
        facts: facts.to_value(),
        seq: 0,
        prev: None,
        parents: vec![*invite],
        words: None,
        not_before: 0,
        time: None,
    };
    Ok(sign_draft(draft, device)?.entry)
}

/// How long one peer gets to send the start, before we try the next.
const FETCH_TIME: Duration = Duration::from_secs(20);

pub(crate) async fn fetch_from_any(
    node: &Node,
    peers: &[PeerAddr],
    journal: Id,
    login: &JoinLogin,
) -> Result<(Start, PeerAddr), DaemonError> {
    if peers.is_empty() {
        return Err(DaemonError::NoPeersInLink);
    }
    let mut last = "every peer in the link is blocked".to_string();
    for peer in peers.iter().filter(|p| !node.is_blocked(&p.id)) {
        let fetched = tokio::time::timeout(FETCH_TIME, node.fetch_start(peer, journal, login));
        match fetched.await {
            Ok(Ok(start)) => return Ok((start, *peer)),
            Ok(Err(error)) => last = error.to_string(),
            Err(_) => last = "no peer in the link answered; is one of them online?".to_string(),
        }
    }
    Err(DaemonError::Network(last))
}

/// Our copy of a journal, from the start a peer sent.
pub(crate) fn start_copy(
    home: &Home,
    link: &Link,
    start: &Start,
) -> Result<(JournalStore, IdentityStore, Identities), DaemonError> {
    let identity_store = IdentityStore::open(&home.identities_dir())?;
    identity_store.add_many(&start.founder_log)?;
    for log in start.history.iter().flat_map(|h| &h.logs) {
        identity_store.add_many(log)?;
    }
    let identities = identity_store.load_all()?;
    let folder = folder_for(home, &link.journal);
    let owners = my_ids(home)?;
    let store = match &start.history {
        // A fork, and we don't have its parent: start from what the peer sent.
        Some(history) => JournalStore::create_fork_from(
            &folder,
            &start.genesis,
            &start.body,
            &history.entries,
            &history.bodies,
            &identities,
            &owners,
        )?,
        // A successor starts from its snapshot; the sync brings what it carries.
        None if !start.snapshot.is_empty() => JournalStore::create_successor(
            &folder,
            &start.genesis,
            &start.body,
            &start.snapshot,
            &identities,
            &owners,
        )?,
        None => JournalStore::create(&folder, &start.genesis, &start.body, &identities, &owners)?,
    };
    Ok((store, identity_store, identities))
}

async fn start_and_sync(
    home: &Home,
    link: &Link,
    branch: u32,
    login: JoinLogin,
    start: Start,
    from: PeerAddr,
    node: &Node,
) -> Result<Joined, DaemonError> {
    let (mut store, identity_store, identities) = start_copy(home, link, &start)?;
    // It waits for its invite, which the sync brings.
    let admit = login.admit.ok_or(DaemonError::NoInviteInLink)?;
    store.add_batch(std::slice::from_ref(&admit), &[], &identities)?;
    let admit = admit.id;
    let folder = folder_for(home, &link.journal);
    fs::write(folder.join("me"), branch.to_string())?;
    fs::write(folder.join("name"), journal_name(&start.body))?;
    let first = FirstSync {
        store,
        identity_store,
        identities,
        me: login.me,
    };
    let (entries, member) = first_sync(home, link, first, from, node, |store| {
        store.state().accepted.contains_key(&admit)
    })
    .await?;
    Ok(Joined {
        journal: link.journal,
        branch,
        member,
        entries,
    })
}

/// A journal we just started here, ready for its first sync.
pub(crate) struct FirstSync {
    pub store: JournalStore,
    pub identity_store: IdentityStore,
    pub identities: Identities,
    pub me: Option<Me>,
}

/// Sync once with `from` and remember the peers. Returns how many entries
/// we hold, and what `check` says about the store afterwards.
pub(crate) async fn first_sync(
    home: &Home,
    link: &Link,
    first: FirstSync,
    from: PeerAddr,
    node: &Node,
    check: impl FnOnce(&JournalStore) -> bool,
) -> Result<(usize, bool), DaemonError> {
    let mut peers = KnownPeers::new();
    peers.add(from.id, from.addr);
    for id in &link.peers {
        peers.add(*id, None);
    }
    let local: Shared = Arc::new(Mutex::new(Local {
        store: first.store,
        identity_store: first.identity_store,
        identities: first.identities,
        me: first.me,
        peers,
        activity: Activity::default(),
    }));
    let ending = node.sync_once(&local, &from).await?;
    let local = local
        .lock()
        .map_err(|_| DaemonError::Network("the sync crashed".into()))?;
    known_peers::save(home, &link.journal, &local.peers)?;
    if ending == Ending::Closed {
        return Err(DaemonError::Network(
            "the peer stopped sharing this journal".into(),
        ));
    }
    Ok((local.store.placed().len(), check(&local.store)))
}

pub(crate) fn journal_name(genesis_body: &[u8]) -> String {
    let body = Body::decode(genesis_body).ok();
    match body
        .as_ref()
        .and_then(|b| b.content.map_get(journal_words_key::NAME))
    {
        Some(Value::Text(name)) => name.clone(),
        _ => String::new(),
    }
}
