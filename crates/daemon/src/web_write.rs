//! Entries a paired browser signs (SPEC §4.4). The gateway seals each one
//! for the browser's key, the browser signs its ID, and it comes back to be
//! checked like an entry from any peer.

use journal_core::identity::{Action, DeviceKind, IdentityState, LogStatus};
use journal_core::journal::{
    Identities, JournalFacts, Status, check_journal_words, read_journal_facts,
};
use journal_core::limits::MAX_ENTRY_BYTES;
use journal_core::{Id, PublicKey, check_body, open_envelope};
use journal_store::{JournalStore, Verdict};
use journal_sync::session::Local;

use crate::content::{comment_words, post_words};
use crate::error::DaemonError;
use crate::read::topics;
use crate::sign::seal_draft;
use crate::write::{draft_for, last_entry_by, refuse_bad_body};

/// What a browser may write, for now.
pub enum WebWrite {
    Post {
        topic: Id,
        title: String,
        text: String,
    },
    Comment {
        post: Id,
        text: String,
    },
}

/// An entry for the browser to sign. `envelope` is its exact bytes, and
/// `id` their hash.
#[derive(Debug)]
pub struct Prepared {
    pub id: Id,
    pub seq: u64,
    pub prev: Option<Id>,
    pub envelope: Vec<u8>,
    pub body: Option<Vec<u8>>,
}

/// How a handed-in entry went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandedIn {
    /// It is in, and shows.
    Shown,
    /// It is in, but waits for a moderator.
    Held,
}

/// Seal the next entry for `key`, whose last entry the browser says is
/// `last`. Refused if the key isn't paired, or this site's chain for it
/// doesn't end there.
pub fn prepare(
    local: &Local,
    key: &PublicKey,
    last: Option<Id>,
    write: &WebWrite,
    now: u64,
) -> Result<Prepared, DaemonError> {
    let store = &local.store;
    let (facts, words) = facts_and_words(store, write)?;
    let author = web_author(&local.identities, key, &store.id(), action_of(&facts)?, now)
        .ok_or(DaemonError::NotPaired)?;
    check_chain(store, key, last)?;
    let draft = draft_for(store, author, key, &facts, Some(words), None);
    let sealed = seal_draft(draft, *key)?;
    let envelope = sealed.envelope.encode().map_err(DaemonError::Entry)?;
    if envelope.len() > MAX_ENTRY_BYTES {
        return Err(DaemonError::Entry(journal_core::EntryError::TooLarge));
    }
    if let Some(bytes) = &sealed.body {
        let body = check_body(&sealed.envelope, bytes).map_err(DaemonError::Entry)?;
        check_journal_words(&facts, &body).map_err(DaemonError::Refused)?;
    }
    Ok(Prepared {
        id: Id::hash_of(&envelope),
        seq: sealed.envelope.seq,
        prev: sealed.envelope.prev,
        envelope,
        body: sealed.body,
    })
}

/// Take a signed entry from a browser: the envelope, then its signature.
pub fn hand_in(
    local: &mut Local,
    signed: &[u8],
    body: Option<Vec<u8>>,
    now: u64,
) -> Result<HandedIn, DaemonError> {
    let entry = open_envelope(signed).map_err(DaemonError::Entry)?;
    let journal = local.store.id();
    if entry.envelope.log != Some(journal) {
        return Err(DaemonError::NotForWeb);
    }
    let facts = read_journal_facts(&entry.envelope).map_err(DaemonError::Refused)?;
    let action = action_of(&facts)?;
    let author = web_author(
        &local.identities,
        &entry.envelope.signer,
        &journal,
        action,
        now,
    );
    if author.is_none() || author != entry.envelope.author {
        return Err(DaemonError::NotPaired);
    }
    if entry.envelope.body_hash != body.as_deref().map(Id::hash_of) {
        return Err(DaemonError::NotForWeb);
    }
    refuse_bad_body(local.store.state(), &entry, &facts, body.as_deref())?;
    let id = entry.id;
    let bodies: Vec<Vec<u8>> = body.into_iter().collect();
    let batch = local
        .store
        .add_batch(&[entry], &bodies, &local.identities)?;
    match batch.entries.first() {
        Some(Verdict::Accepted | Verdict::Known) => Ok(shown_or_held(&local.store, &id)),
        Some(Verdict::Refused(error)) => Err(DaemonError::Refused(*error)),
        Some(Verdict::Waiting | Verdict::PendingFull) => Err(DaemonError::SiteBehind),
        Some(Verdict::Void) | None => Err(DaemonError::NotAccepted),
    }
}

fn facts_and_words(
    store: &JournalStore,
    write: &WebWrite,
) -> Result<(JournalFacts, journal_core::cbor::Value), DaemonError> {
    match write {
        WebWrite::Post { topic, title, text } => {
            if !topics(store)?.iter().any(|t| t.id == *topic) {
                return Err(DaemonError::NoSuchTopic);
            }
            let facts = JournalFacts::PostCreate { topic: *topic };
            Ok((facts, post_words(title, text, &[])))
        }
        WebWrite::Comment { post, text } => {
            if store.viewer().post(post).is_none() {
                return Err(DaemonError::NoSuchPost);
            }
            let facts = JournalFacts::CommentCreate { post: *post };
            Ok((facts, comment_words(text, &[], &[])))
        }
    }
}

fn action_of(facts: &JournalFacts) -> Result<Action, DaemonError> {
    match facts {
        JournalFacts::PostCreate { .. } => Ok(Action::Post),
        JournalFacts::CommentCreate { .. } => Ok(Action::Comment),
        _ => Err(DaemonError::NotForWeb),
    }
}

/// Who `key` writes for here: someone who gave it a live `web` cert that
/// allows `action`.
pub fn web_author(
    identities: &Identities,
    key: &PublicKey,
    journal: &Id,
    action: Action,
    now: u64,
) -> Option<Id> {
    identities
        .iter()
        .find(|(_, state)| has_live_web_cert(state, key, journal, action, now))
        .map(|(id, _)| *id)
}

fn has_live_web_cert(
    state: &IdentityState,
    key: &PublicKey,
    journal: &Id,
    action: Action,
    now: u64,
) -> bool {
    if matches!(state.status, LogStatus::Retired { .. }) {
        return false;
    }
    state.certs.iter().any(|record| {
        let cert = &record.cert;
        record.revoked.is_none()
            && cert.device_pub == *key
            && cert.kind == DeviceKind::Web
            && cert.kind.allows(action)
            && cert.covers(journal, action)
            && now < cert.expires
    })
}

/// The browser's last entry must be this site's last one for its key.
fn check_chain(store: &JournalStore, key: &PublicKey, last: Option<Id>) -> Result<(), DaemonError> {
    let placed = store.placed();
    let ours = last_entry_by(placed, key, &store.id()).map(|e| e.id);
    if ours == last {
        return Ok(());
    }
    match last {
        Some(id) if !placed.iter().any(|e| e.id == id) => Err(DaemonError::SiteBehind),
        _ => Err(DaemonError::OutOfStep),
    }
}

fn shown_or_held(store: &JournalStore, id: &Id) -> HandedIn {
    match store.viewer().status(id) {
        Status::Held => HandedIn::Held,
        _ => HandedIn::Shown,
    }
}
