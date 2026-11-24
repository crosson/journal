//! Joining from an export folder, and taking in someone's export
//! (SPEC §6.6, §13.7): sharing with no network, as on a USB stick.

use std::fs;
use std::path::Path;

use journal_core::body::Body;
use journal_core::cbor::Value;
use journal_core::journal::{InviteProof, JournalFacts};
use journal_core::registry::journal_words_key;
use journal_core::{Id, Seed, SignedEnvelope, invite_key};
use journal_store::{IdentityStore, JournalStore, Verdict};
use journal_sync::peers::KnownPeers;

use crate::error::DaemonError;
use crate::export::{Export, read_export};
use crate::hex::digest_hex;
use crate::home::Home;
use crate::journals::{OpenJournal, folder_for, my_ids};
use crate::known_peers;
use crate::links::{Link, read_link};
use crate::me;
use crate::write::write_entry;

/// What taking in an export did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Took {
    pub new: usize,
    pub waiting: usize,
    pub refused: usize,
}

/// Join with an invite link, reading the journal from an export folder.
/// You get a fresh identity, which signs its own admit (SPEC §6.6).
pub fn join(home: &Home, seed: &Seed, link: &str, dir: &Path) -> Result<OpenJournal, DaemonError> {
    let Link {
        journal,
        secret,
        peers,
        ..
    } = read_link(link)?;
    let secret = secret.ok_or(DaemonError::NoInviteInLink)?;
    let folder = folder_for(home, &journal);
    if folder.exists() {
        return Err(DaemonError::AlreadyHere);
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
) -> Result<OpenJournal, DaemonError> {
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
pub fn import(home: &Home, dir: &Path) -> Result<(Id, Took), DaemonError> {
    let export = read_export(dir, None)?;
    if !folder_for(home, &export.journal).exists() {
        return Err(DaemonError::JoinFirst);
    }
    take_identities(home, &export)?;
    let mut open = crate::journals::open(home, &digest_hex(&export.journal))?;
    let took = take_entries(&mut open.store, &export, &open.identities)?;
    Ok((export.journal, took))
}

fn take_identities(home: &Home, export: &Export) -> Result<(), DaemonError> {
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
fn start_store(home: &Home, export: &Export) -> Result<JournalStore, DaemonError> {
    let genesis = genesis_of(export)?;
    let hash = genesis
        .envelope
        .body_hash
        .ok_or(DaemonError::NoGenesisInExport)?;
    let body = export
        .bodies
        .iter()
        .find(|b| Id::hash_of(b) == hash)
        .ok_or(DaemonError::NoGenesisInExport)?;
    let identities = IdentityStore::open(&home.identities_dir())?.load_all()?;
    let folder = folder_for(home, &export.journal);
    let owners = my_ids(home)?;
    let mut store = JournalStore::create(&folder, genesis, body, &identities, &owners)?;
    take_entries(&mut store, export, &identities)?;
    Ok(store)
}

/// The accepted invite whose key this secret makes.
fn find_invite(store: &JournalStore, secret: &[u8; 32]) -> Result<Id, DaemonError> {
    let wanted = invite_key(secret).public_key();
    store
        .state()
        .accepted
        .iter()
        .find(|(_, a)| matches!(&a.facts, JournalFacts::InviteCreate { invite_pub, .. } if *invite_pub == wanted))
        .map(|(id, _)| *id)
        .ok_or(DaemonError::NoSuchInvite)
}

fn take_entries(
    store: &mut JournalStore,
    export: &Export,
    identities: &journal_core::journal::Identities,
) -> Result<Took, DaemonError> {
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

fn genesis_of(export: &Export) -> Result<&SignedEnvelope, DaemonError> {
    export
        .entries
        .iter()
        .find(|e| e.id == export.journal)
        .ok_or(DaemonError::NoGenesisInExport)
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
