//! Entries a paired browser signs (SPEC §4.4). The gateway seals each one
//! for the browser's key, the browser signs its ID, and it comes back to be
//! checked like an entry from any peer.

use journal_core::cbor::Value;
use journal_core::identity::{Action, DeviceKind, IdentityState, LogStatus};
use journal_core::journal::{
    Identities, InviteProof, JournalFacts, Status, check_journal_words, read_journal_facts,
};
use journal_core::limits::MAX_ENTRY_BYTES;
use journal_core::{Id, PublicKey, check_body, open_envelope};
use journal_store::{JournalStore, Verdict};
use journal_sync::session::Local;

use crate::content::{comment_words, edit_words, post_words};
use crate::error::DaemonError;
use crate::read::topics;
use crate::sign::seal_draft;
use crate::web_mentions::to_saved;
use crate::web_signup::check_join;
use crate::write::{draft_for, last_entry_by, refuse_bad_body};

/// What a browser may write, for now (SPEC §4.4).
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
    Star {
        post: Id,
        on: bool,
    },
    /// New words for your post or comment. Only a post has a title.
    /// Mentions come as `@~name` (see `web_mentions`).
    Edit {
        target: Id,
        title: Option<String>,
        text: String,
    },
    Delete {
        target: Id,
    },
    /// Join this journal as someone signed up on the site already, with an
    /// invite's proof if it needs one.
    Join {
        invite: Option<InviteProof>,
    },
    /// An invite for `uses` people. The browser keeps the secret and sends
    /// only the invite key's public half (SPEC §6.6).
    Invite {
        invite_pub: PublicKey,
        uses: u16,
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
    let facts = facts_of(store, write)?;
    let action = action_of(&facts)?;
    let author = web_author(&local.identities, key, &store.id(), action, now)
        .ok_or(DaemonError::NotPaired)?;
    check_yours(store, write, &author)?;
    if let WebWrite::Join { invite } = write {
        check_join(local, &author, invite.as_ref())?;
    }
    check_chain(store, key, last)?;
    let words = words_of(store, write);
    let draft = draft_for(store, author, key, &facts, words, None);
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
/// Returns the entry's ID, so it can be announced, and how it went.
pub fn hand_in(
    local: &mut Local,
    signed: &[u8],
    body: Option<Vec<u8>>,
    now: u64,
) -> Result<(Id, HandedIn), DaemonError> {
    let entry = open_envelope(signed).map_err(DaemonError::Entry)?;
    let journal = local.store.id();
    if entry.envelope.log != Some(journal) {
        return Err(DaemonError::NotForWeb);
    }
    let facts = read_journal_facts(&entry.envelope).map_err(DaemonError::Refused)?;
    let action = action_of(&facts)?;
    let signer = entry.envelope.signer;
    let author = web_author(&local.identities, &signer, &journal, action, now);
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
        Some(Verdict::Accepted | Verdict::Known) => Ok((id, shown_or_held(&local.store, &id))),
        Some(Verdict::Refused(error)) => Err(DaemonError::Refused(*error)),
        Some(Verdict::Waiting | Verdict::PendingFull) => Err(DaemonError::SiteBehind),
        Some(Verdict::Void) | None => Err(DaemonError::NotAccepted),
    }
}

/// The entry's facts. What it points at must be here.
fn facts_of(store: &JournalStore, write: &WebWrite) -> Result<JournalFacts, DaemonError> {
    let viewer = store.viewer();
    match write {
        WebWrite::Post { topic, .. } => {
            if !topics(store)?.iter().any(|t| t.id == *topic) {
                return Err(DaemonError::NoSuchTopic);
            }
            Ok(JournalFacts::PostCreate { topic: *topic })
        }
        WebWrite::Comment { post, .. } => {
            viewer.post(post).ok_or(DaemonError::NoSuchPost)?;
            Ok(JournalFacts::CommentCreate { post: *post })
        }
        WebWrite::Star { post, on } => {
            viewer.post(post).ok_or(DaemonError::NoSuchPost)?;
            Ok(JournalFacts::StarSet {
                post: *post,
                on: *on,
            })
        }
        WebWrite::Edit { target, title, .. } => {
            let is_post = viewer.post(target).is_some();
            if !is_post && viewer.comment(target).is_none() {
                return Err(DaemonError::NoSuchEntry);
            }
            if title.is_some() != is_post {
                return Err(DaemonError::NotForWeb);
            }
            Ok(JournalFacts::ContentEdit { target: *target })
        }
        WebWrite::Delete { target } => {
            if viewer.post(target).is_none() && viewer.comment(target).is_none() {
                return Err(DaemonError::NoSuchEntry);
            }
            Ok(JournalFacts::ContentDelete { target: *target })
        }
        WebWrite::Join { invite } => Ok(JournalFacts::MemberAdmit { invite: *invite }),
        WebWrite::Invite { invite_pub, uses } => Ok(JournalFacts::InviteCreate {
            invite_pub: *invite_pub,
            uses: *uses,
        }),
    }
}

/// Edit and delete are for your own words, as in the app: edit only
/// while shown, delete until deleted.
fn check_yours(store: &JournalStore, write: &WebWrite, author: &Id) -> Result<(), DaemonError> {
    let (target, editing) = match write {
        WebWrite::Edit { target, .. } => (target, true),
        WebWrite::Delete { target } => (target, false),
        _ => return Ok(()),
    };
    let viewer = store.viewer();
    let found = match viewer.post(target) {
        Some(post) => Some((post.author, post.status)),
        None => viewer.comment(target).map(|c| (c.author, c.status)),
    };
    let (owner, status) = found.ok_or(DaemonError::NoSuchEntry)?;
    if owner != *author {
        return Err(DaemonError::NotYourEntry);
    }
    let done = if editing {
        status != Status::Shown
    } else {
        status == Status::Deleted
    };
    if done {
        return Err(DaemonError::NothingToChange);
    }
    Ok(())
}

fn words_of(store: &JournalStore, write: &WebWrite) -> Option<Value> {
    match write {
        WebWrite::Post { title, text, .. } => Some(post_words(title, text, &[])),
        WebWrite::Comment { text, .. } => Some(comment_words(text, &[], &[])),
        WebWrite::Edit {
            target,
            title,
            text,
        } => {
            let before = store.viewer().shown_mentions(target);
            let (text, mentions) = to_saved(text, &before);
            Some(edit_words(title.as_deref(), &text, &mentions))
        }
        WebWrite::Star { .. }
        | WebWrite::Delete { .. }
        | WebWrite::Join { .. }
        | WebWrite::Invite { .. } => None,
    }
}

fn action_of(facts: &JournalFacts) -> Result<Action, DaemonError> {
    match facts {
        JournalFacts::PostCreate { .. } => Ok(Action::Post),
        JournalFacts::CommentCreate { .. } => Ok(Action::Comment),
        JournalFacts::StarSet { .. } => Ok(Action::Star),
        JournalFacts::ContentEdit { .. } => Ok(Action::Edit),
        JournalFacts::ContentDelete { .. } => Ok(Action::Delete),
        // Joining needs `post`, as in the journal's rules.
        JournalFacts::MemberAdmit { .. } => Ok(Action::Post),
        JournalFacts::InviteCreate { .. } => Ok(Action::Invite),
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

pub(crate) fn shown_or_held(store: &JournalStore, id: &Id) -> HandedIn {
    match store.viewer().status(id) {
        Status::Held => HandedIn::Held,
        _ => HandedIn::Shown,
    }
}
