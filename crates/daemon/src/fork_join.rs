//! Joining a fork over the network (SPEC §7.4). You are already a member
//! through the parent, so there is no invite: fetch the fork's genesis,
//! build the fork from your copy of the parent, then sync the rest.

use std::fs;

use crate::Node;
use journal_core::Id;
use journal_core::journal::Identities;
use journal_store::{IdentityStore, JournalStore};
use journal_sync::join::{JoinLogin, Start};
use journal_sync::net::Shared;
use journal_sync::peers::KnownPeers;
use journal_sync::session::Me;

use crate::Home;
use crate::error::DaemonError;
use crate::hex::digest_hex;
use crate::journals::{self, folder_for, my_ids};
use crate::links::Link;
use crate::me::MyIdentity;
use crate::net_join::{FirstSync, Joined, fetch_from_any, first_sync, journal_name, peers_to_try};
use crate::peer::Via;

/// Join the fork or new volume in `link`, made from `parent`, which you
/// must have here. `parent_open` is it, if you have it open already.
pub async fn join_fork_online(
    home: &Home,
    link: &Link,
    parent: Id,
    parent_open: Option<Shared>,
    via: Option<Via>,
    node: &Node,
) -> Result<Joined, DaemonError> {
    let folder = folder_for(home, &link.journal);
    if folder.exists() {
        return Err(DaemonError::AlreadyHere);
    }
    let need_parent = |error| match error {
        DaemonError::NoSuchJournal(_) | DaemonError::NotYours(_) => {
            DaemonError::NeedParent(digest_hex(&parent))
        }
        other => other,
    };
    let parent_shared = match parent_open {
        Some(shared) => shared,
        None => {
            let open = journals::open(home, &digest_hex(&parent)).map_err(need_parent)?;
            journals::share(home, open, KnownPeers::new())?
        }
    };
    let MyIdentity { branch, id, device } = journals::me_in(home, &parent).map_err(need_parent)?;
    let identity_store = IdentityStore::open(&home.identities_dir())?;
    let login = JoinLogin {
        me: Some(Me {
            identity: id,
            device,
        }),
        log: identity_store.entries(&id)?,
        admit: None,
        needs_history: false,
        snapshot: link.snapshot,
    };
    let peers = peers_to_try(link, via);
    let (start, from) = fetch_from_any(node, &peers, link.journal, &login).await?;
    // The parent is locked only while the fork is built, never across a wait.
    let made = match parent_shared.lock() {
        Ok(held) => start_fork(home, link, branch, &start, &held.store, identity_store),
        Err(_) => Err(DaemonError::Network(
            "the parent journal stopped working".into(),
        )),
    };
    drop(parent_shared);
    let result = match made {
        Ok((store, identity_store, identities)) => {
            let first = FirstSync {
                store,
                identity_store,
                identities,
                me: login.me,
            };
            let member = |store: &JournalStore| store.state().current().is_member(&id);
            first_sync(home, link, first, from, node, member).await
        }
        Err(error) => Err(error),
    };
    match result {
        Ok((entries, member)) => Ok(Joined {
            journal: link.journal,
            branch,
            member,
            entries,
        }),
        Err(error) => {
            // Leave nothing half joined, so trying again starts clean.
            if folder.exists() {
                fs::remove_dir_all(&folder)?;
            }
            Err(error)
        }
    }
}

/// The fork's folder, from its genesis and our copy of the parent. It
/// must really be a fork of that parent.
fn start_fork(
    home: &Home,
    link: &Link,
    branch: u32,
    start: &Start,
    parent: &JournalStore,
    identity_store: IdentityStore,
) -> Result<(JournalStore, IdentityStore, Identities), DaemonError> {
    identity_store.add_many(&start.founder_log)?;
    let identities = identity_store.load_all()?;
    let folder = folder_for(home, &link.journal);
    let owners = my_ids(home)?;
    let store = match start.snapshot.is_empty() {
        true => JournalStore::create_fork(
            &folder,
            &start.genesis,
            &start.body,
            parent,
            &identities,
            &owners,
        )?,
        // A successor: what it carries comes with the sync.
        false => JournalStore::create_successor(
            &folder,
            &start.genesis,
            &start.body,
            &start.snapshot,
            &identities,
            &owners,
        )?,
    };
    fs::write(folder.join("me"), branch.to_string())?;
    fs::write(folder.join("name"), journal_name(&start.body))?;
    Ok((store, identity_store, identities))
}
