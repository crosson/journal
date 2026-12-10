//! A journal's info page: what it is, who runs it, and how busy it is.
//! Times are claimed, never trusted (SPEC §11).

use std::fs;
use std::path::Path;

use journal_core::Id;
use journal_core::body::Body;
use journal_core::cbor::Value;
use journal_core::display::{Sigil, sigil};
use journal_core::journal::{JournalFacts, ParentKind};
use journal_core::registry::journal_words_key;
use journal_store::JournalStore;
use serde::Serialize;

use crate::error::DaemonError;
use crate::json;
use crate::read::{MemberItem, members, name_of};

#[derive(Debug, Serialize)]
pub struct JournalInfo {
    pub description: String,
    pub protocol: u16,
    pub images: &'static str,
    /// What the genesis claims; 1 if it says nothing (SPEC §7.2).
    pub volume: u64,
    /// When the founder's clock said it started.
    pub started: u64,
    #[serde(serialize_with = "json::id")]
    pub founder: Id,
    pub founder_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub founder_sigil: Sigil,
    pub private: bool,
    pub admission: &'static str,
    pub probation_posts: u16,
    pub probation_approval: bool,
    pub invite_quota: u16,
    pub post_max_bytes: u32,
    pub archive_warn_bytes: u64,
    /// Admins first, then mods.
    pub staff: Vec<MemberItem>,
    pub members: usize,
    pub posts: u64,
    pub comments: u64,
    pub posts_this_week: u64,
    pub posts_this_month: u64,
    pub last_activity: Option<u64>,
    /// Entries this computer holds.
    pub entries: usize,
    /// What the journal's folder takes on this computer.
    pub disk_bytes: u64,
    #[serde(serialize_with = "json::optional_id")]
    pub forked_from: Option<Id>,
    #[serde(serialize_with = "json::optional_id")]
    pub follows: Option<Id>,
    pub archived: bool,
    #[serde(serialize_with = "json::optional_id")]
    pub continues_in: Option<Id>,
    /// The newest entry by anyone who is an admin now (SPEC §7.4).
    pub last_admin_activity: Option<u64>,
}

pub fn info(store: &JournalStore, folder: &Path, now: u64) -> Result<JournalInfo, DaemonError> {
    let state = store.state();
    let settings = state.current();
    let knobs = settings.knobs;
    let genesis = store.placed().iter().find(|e| e.id == store.id());
    let started = genesis.map_or(0, |e| e.envelope.ts);
    let words = genesis_words(store)?;
    let parent = match state.accepted.get(&store.id()).map(|a| &a.facts) {
        Some(JournalFacts::Genesis { parent, .. }) => parent.clone(),
        _ => None,
    };
    let lineage = |kind: ParentKind| {
        parent
            .as_ref()
            .filter(|p| p.kind == kind)
            .map(|p| p.journal)
    };
    let archive = store.viewer().archived();
    let everyone = members(store);
    let activity = store.index().activity(now)?;
    Ok(JournalInfo {
        description: description_in(words.as_ref()),
        protocol: knobs.protocol,
        images: knobs.images.name(),
        volume: volume_in(words.as_ref()),
        started,
        founder: state.founder,
        founder_name: name_of(&state.founder),
        founder_sigil: sigil(&state.founder),
        private: store.is_private(),
        admission: knobs.admission.name(),
        probation_posts: knobs.probation_posts,
        probation_approval: knobs.probation_approval,
        invite_quota: knobs.invite_quota,
        post_max_bytes: knobs.post_max_bytes,
        archive_warn_bytes: knobs.archive_warn_bytes,
        members: everyone.len(),
        staff: everyone.into_iter().filter(|m| m.role.is_some()).collect(),
        posts: activity.posts,
        comments: activity.comments,
        posts_this_week: activity.posts_this_week,
        posts_this_month: activity.posts_this_month,
        last_activity: activity.last_activity,
        entries: store.placed().len(),
        disk_bytes: folder_bytes(folder),
        forked_from: lineage(ParentKind::Fork),
        follows: lineage(ParentKind::Successor),
        archived: archive.is_some(),
        continues_in: archive.and_then(|a| a.successor),
        last_admin_activity: store
            .placed()
            .iter()
            .filter(|e| e.envelope.author.is_some_and(|a| settings.is_admin(&a)))
            .map(|e| e.envelope.ts)
            .max(),
    })
}

/// What the journal says it is about; empty if it says nothing.
pub fn description_of(store: &JournalStore) -> Result<String, DaemonError> {
    Ok(description_in(genesis_words(store)?.as_ref()))
}

fn description_in(words: Option<&Body>) -> String {
    match words.map(|b| b.content.map_get(journal_words_key::DESCRIPTION)) {
        Some(Some(Value::Text(text))) => text.clone(),
        _ => String::new(),
    }
}

/// The journal's volume number: 1 unless its genesis says more.
pub fn volume_of(store: &JournalStore) -> Result<u64, DaemonError> {
    Ok(volume_in(genesis_words(store)?.as_ref()))
}

fn volume_in(words: Option<&Body>) -> u64 {
    match words.map(|b| b.content.map_get(journal_words_key::VOLUME)) {
        Some(Some(Value::Uint(n))) if *n >= 2 => *n,
        _ => 1,
    }
}

/// The genesis body, if we have it and it reads.
fn genesis_words(store: &JournalStore) -> Result<Option<Body>, DaemonError> {
    let genesis = store.placed().iter().find(|e| e.id == store.id());
    let Some(hash) = genesis.and_then(|e| e.envelope.body_hash) else {
        return Ok(None);
    };
    Ok(store.body(&hash)?.and_then(|b| Body::decode(&b).ok()))
}

/// Every file under `folder`, added up. Only a guide: a file we can't read
/// counts as nothing.
pub fn folder_bytes(folder: &Path) -> u64 {
    let Ok(items) = fs::read_dir(folder) else {
        return 0;
    };
    let mut total: u64 = 0;
    for item in items.flatten() {
        let Ok(kind) = item.file_type() else {
            continue;
        };
        let size = if kind.is_dir() {
            folder_bytes(&item.path())
        } else if kind.is_file() {
            item.metadata().map_or(0, |m| m.len())
        } else {
            0
        };
        total = total.saturating_add(size);
    }
    total
}
