//! Invites, joining, and taking in someone's export (SPEC §6.6, §12).

use std::fs;
use std::path::Path;

use journal_core::body::Body;
use journal_core::cbor::Value;
use journal_core::journal::{InviteProof, JournalFacts};
use journal_core::registry::journal_words_key;
use journal_core::{Id, Seed, SignedEnvelope, invite_key};
use journal_store::{IdentityStore, JournalStore, Verdict};
use journal_sync::peers::KnownPeers;

use crate::error::CliError;
use crate::export::{Export, read_export};
use crate::known_peers;
use journal_daemon::Home;
use journal_daemon::hex::{digest_hex, from_hex, id_from_hex, id_to_hex, to_hex};
use journal_daemon::journals::{OpenJournal, folder_for, my_ids};
use journal_daemon::me;
use journal_daemon::sign::random_32;
use journal_daemon::write::write_entry;

/// What taking in an export did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub new: usize,
    pub waiting: usize,
    pub refused: usize,
}

/// What a journal link says (SPEC §6.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub journal: Id,
    pub secret: Option<[u8; 32]>,
    /// Node IDs to sync with first.
    pub peers: Vec<[u8; 32]>,
    /// The invite entry, so a joiner can admit themselves before holding
    /// the journal (SPEC §6.6).
    pub entry: Option<Id>,
    /// For a fork: the journal it came from. Its members join with no
    /// invite, using the identity they have there (SPEC §7.4).
    pub from: Option<Id>,
    /// For a successor: its snapshot's last part, to fetch the snapshot by.
    pub snapshot: Option<Id>,
}

/// A link to this journal with no invite, for people already in it:
/// `jrnl:<journal>?peer=<our node>`, plus `&from=<parent>` for a fork or
/// successor, and `&snapshot=<last part>` for a successor.
pub fn share_link(open: &OpenJournal, node: &[u8; 32]) -> String {
    let mut link = format!("jrnl:{}?peer={}", id_to_hex(&open.store.id()), to_hex(node));
    if let Some(parent) = parent_of(open) {
        link.push_str(&format!("&from={}", id_to_hex(&parent)));
    }
    link.push_str(&snapshot_part(open));
    link
}

/// `&snapshot=<last part>` for a successor; nothing for others.
fn snapshot_part(open: &OpenJournal) -> String {
    match &open.store.state().snapshot {
        Some(start) => format!("&snapshot={}", id_to_hex(&start.end)),
        None => String::new(),
    }
}

/// The journal this one was forked from, if any.
fn parent_of(open: &OpenJournal) -> Option<Id> {
    let state = open.store.state();
    match state.accepted.get(&state.id).map(|genesis| &genesis.facts) {
        Some(JournalFacts::Genesis {
            parent: Some(parent),
            ..
        }) => Some(parent.journal),
        _ => None,
    }
}

/// Make an invite and return its link:
/// `jrnl:<journal>?peer=<our node>&invite=<secret>&entry=<invite entry>`.
pub fn invite(open: &mut OpenJournal, uses: u16, node: &[u8; 32]) -> Result<String, CliError> {
    let secret = random_32()?;
    let facts = JournalFacts::InviteCreate {
        invite_pub: invite_key(&secret).public_key(),
        uses,
    };
    let entry = write_entry(open, &facts, None)?;
    Ok(format!(
        "jrnl:{}?peer={}&invite={}&entry={}{}",
        id_to_hex(&open.store.id()),
        to_hex(node),
        to_hex(&secret),
        id_to_hex(&entry),
        snapshot_part(open)
    ))
}

/// Read a journal link. Parts we don't know are skipped, for links made
/// by newer clients.
pub fn read_link(link: &str) -> Result<Link, CliError> {
    let bad = || CliError::BadLink(link.to_string());
    let rest = link.strip_prefix("jrnl:").ok_or_else(bad)?;
    let (journal, query) = rest.split_once('?').unwrap_or((rest, ""));
    let journal = id_from_hex(journal).ok_or_else(bad)?;
    let mut secret = None;
    let mut peers = Vec::new();
    let mut entry = None;
    let mut from = None;
    let mut snapshot = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        if let Some(value) = pair.strip_prefix("invite=") {
            secret = Some(bytes_32(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("peer=") {
            peers.push(bytes_32(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("entry=") {
            entry = Some(id_from_hex(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("from=") {
            from = Some(id_from_hex(value).ok_or_else(bad)?);
        } else if let Some(value) = pair.strip_prefix("snapshot=") {
            snapshot = Some(id_from_hex(value).ok_or_else(bad)?);
        }
    }
    Ok(Link {
        journal,
        secret,
        peers,
        entry,
        from,
        snapshot,
    })
}

fn bytes_32(hex: &str) -> Option<[u8; 32]> {
    from_hex(hex).and_then(|b| b.try_into().ok())
}

/// Join with an invite link, reading the journal from an export folder.
/// You get a fresh identity, which signs its own admit (SPEC §6.6).
pub fn join(home: &Home, seed: &Seed, link: &str, dir: &Path) -> Result<OpenJournal, CliError> {
    let Link {
        journal,
        secret,
        peers,
        ..
    } = read_link(link)?;
    let secret = secret.ok_or(CliError::NoInviteInLink)?;
    let folder = folder_for(home, &journal);
    if folder.exists() {
        return Err(CliError::AlreadyHere);
    }
    let export = read_export(dir, Some(journal))?;
    take_identities(home, &export)?;
    let result = start_and_admit(home, seed, &export, &secret);
    if result.is_err() && folder.exists() {
        // Leave nothing half joined, so trying again starts clean.
        fs::remove_dir_all(&folder)?;
    }
    let open = result?;
    fs::write(folder.join("me"), open.me.branch.to_string())?;
    fs::write(folder.join("name"), journal_name(&export))?;
    let mut known = KnownPeers::new();
    for peer in peers {
        known.add(peer, None);
    }
    known_peers::save(home, &journal, &known)?;
    Ok(open)
}

/// Start the journal from the export, check the invite is there, then make
/// a fresh identity and sign its admit with the invite key.
fn start_and_admit(
    home: &Home,
    seed: &Seed,
    export: &Export,
    secret: &[u8; 32],
) -> Result<OpenJournal, CliError> {
    let store = start_store(home, export)?;
    let invite = find_invite(&store, secret)?;
    let me = me::new_identity(home, seed)?;
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let sig = invite_key(secret).sign_invite(&export.journal, &me.id);
    let mut open = OpenJournal {
        store,
        me,
        identities,
    };
    let admit = JournalFacts::MemberAdmit {
        invite: Some(InviteProof { invite, sig }),
    };
    write_entry(&mut open, &admit, None)?;
    Ok(open)
}

/// Take in someone's export of a journal you are already in.
pub fn import(home: &Home, dir: &Path) -> Result<(Id, Took), CliError> {
    let export = read_export(dir, None)?;
    if !folder_for(home, &export.journal).exists() {
        return Err(CliError::JoinFirst);
    }
    take_identities(home, &export)?;
    let mut open = journal_daemon::journals::open(home, &digest_hex(&export.journal))?;
    let took = take_entries(&mut open.store, &export, &open.identities)?;
    Ok((export.journal, took))
}

fn take_identities(home: &Home, export: &Export) -> Result<(), CliError> {
    let store = IdentityStore::open(&home.identities_dir())?;
    for entry in &export.identity_entries {
        store.add(entry)?;
    }
    // A wrong or old profile body is simply not kept.
    for (identity, body) in &export.profiles {
        store.add_profile(identity, body)?;
    }
    Ok(())
}

/// A new journal folder from the export's genesis, then everything else.
fn start_store(home: &Home, export: &Export) -> Result<JournalStore, CliError> {
    let genesis = genesis_of(export)?;
    let hash = genesis
        .envelope
        .body_hash
        .ok_or(CliError::NoGenesisInExport)?;
    let body = export
        .bodies
        .iter()
        .find(|b| Id::hash_of(b) == hash)
        .ok_or(CliError::NoGenesisInExport)?;
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let folder = folder_for(home, &export.journal);
    let owners = my_ids(home)?;
    let mut store = JournalStore::create(&folder, genesis, body, &identities, &owners)?;
    take_entries(&mut store, export, &identities)?;
    Ok(store)
}

/// The accepted invite whose key this secret makes.
fn find_invite(store: &JournalStore, secret: &[u8; 32]) -> Result<Id, CliError> {
    let wanted = invite_key(secret).public_key();
    store
        .state()
        .accepted
        .iter()
        .find(|(_, a)| matches!(&a.facts, JournalFacts::InviteCreate { invite_pub, .. } if *invite_pub == wanted))
        .map(|(id, _)| *id)
        .ok_or(CliError::NoSuchInvite)
}

fn take_entries(
    store: &mut JournalStore,
    export: &Export,
    identities: &journal_core::journal::Identities,
) -> Result<Took, CliError> {
    let batch = store.add_batch(&export.entries, &export.bodies, identities)?;
    let mut took = Took::default();
    for verdict in batch.entries {
        match verdict {
            Verdict::Accepted | Verdict::Void => took.new += 1,
            Verdict::Waiting | Verdict::PendingFull => took.waiting += 1,
            Verdict::Refused(_) => took.refused += 1,
            Verdict::Known => {}
        }
    }
    Ok(took)
}

fn genesis_of(export: &Export) -> Result<&SignedEnvelope, CliError> {
    export
        .entries
        .iter()
        .find(|e| e.id == export.journal)
        .ok_or(CliError::NoGenesisInExport)
}

fn journal_name(export: &Export) -> String {
    let body = genesis_of(export)
        .ok()
        .and_then(|g| g.envelope.body_hash)
        .and_then(|hash| export.bodies.iter().find(|b| Id::hash_of(b) == hash))
        .and_then(|bytes| Body::decode(bytes).ok());
    match body
        .as_ref()
        .and_then(|b| b.content.map_get(journal_words_key::NAME))
    {
        Some(Value::Text(name)) => name.clone(),
        _ => String::new(),
    }
}
