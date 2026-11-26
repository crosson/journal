//! Finding members to mention as you type (SPEC §12.1). Built for big
//! journals: names are gathered once into a list in memory, and each
//! keystroke only looks through that list.

use std::collections::{BTreeMap, BTreeSet};

use journal_core::Id;
use journal_core::display::{Sigil, sigil};
use journal_store::{IdentityStore, JournalStore, Page};

use crate::error::DaemonError;
use serde::Serialize;

use crate::hex::id_from_hex;
use crate::json;
use crate::petnames::Petnames;
use crate::read::name_of;

/// The most people one search returns.
pub const MAX_FOUND: usize = 8;

/// How many of a post's comments we look at to find who is in it.
const LOOK_AT_COMMENTS: usize = 500;

/// A member, with the names you might type to find them. Built once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: Id,
    /// Their "~name", like "~lusab-dorif".
    pub tilde: String,
    /// The name they give themself, if any.
    pub own: Option<String>,
    /// Both names in lower case, without the "~": made once, not per key.
    lower: Vec<String>,
}

impl Candidate {
    pub fn new(id: Id, tilde: String, own: Option<String>) -> Candidate {
        let mut lower = vec![tilde.trim_start_matches('~').to_lowercase()];
        lower.extend(own.as_deref().map(str::to_lowercase));
        Candidate {
            id,
            tilde,
            own,
            lower,
        }
    }
}

/// One person found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    #[serde(serialize_with = "json::id")]
    pub id: Id,
    pub name: String,
    #[serde(serialize_with = "json::sigil")]
    pub sigil: Sigil,
}

/// Every member now, with their names. One pass; keep the result until
/// the journal changes.
pub fn candidates(store: &JournalStore, identities: &IdentityStore) -> Vec<Candidate> {
    store
        .state()
        .current()
        .members
        .iter()
        .map(|member| {
            let own = identities
                .profile(&member.identity)
                .ok()
                .flatten()
                .and_then(|p| p.display_name);
            Candidate::new(member.identity, name_of(&member.identity), own)
        })
        .collect()
}

/// Up to `MAX_FOUND` people whose petname, own name, or "~name" starts
/// with `query`, or has a word that does. People in `first` (say, those
/// in this post) come first, then people you named, then everyone else.
/// You never find yourself.
pub fn find_people(
    candidates: &[Candidate],
    petnames: &Petnames,
    query: &str,
    first: &BTreeSet<Id>,
    me: &Id,
) -> Vec<Found> {
    let wanted = query.trim().trim_start_matches('~').to_lowercase();
    // You have few petnames; look them up by ID, in lower case, once.
    let pets: BTreeMap<Id, String> = petnames
        .all()
        .iter()
        .filter_map(|(hex, name)| Some((id_from_hex(hex)?, name.to_lowercase())))
        .collect();
    let mut matches: Vec<(u8, &str, &Candidate)> = Vec::new();
    for candidate in candidates.iter().filter(|c| c.id != *me) {
        let pet = pets.get(&candidate.id).map(String::as_str);
        let found = pet.is_some_and(|p| matches_name(p, &wanted))
            || candidate.lower.iter().any(|n| matches_name(n, &wanted));
        if !found {
            continue;
        }
        let rank = match (first.contains(&candidate.id), pet.is_some()) {
            (true, _) => 0,
            (false, true) => 1,
            (false, false) => 2,
        };
        let shown = pet.unwrap_or(candidate.lower.last().map_or("", String::as_str));
        matches.push((rank, shown, candidate));
    }
    let order = |a: &(u8, &str, &Candidate), b: &(u8, &str, &Candidate)| {
        (a.0, a.1, a.2.id).cmp(&(b.0, b.1, b.2.id))
    };
    // Pick the best few first, so a big journal doesn't sort everyone.
    if matches.len() > MAX_FOUND {
        matches.select_nth_unstable_by(MAX_FOUND - 1, order);
        matches.truncate(MAX_FOUND);
    }
    matches.sort_by(order);
    matches
        .into_iter()
        .map(|(_, _, c)| Found {
            id: c.id,
            name: c.tilde.clone(),
            sigil: sigil(&c.id),
        })
        .collect()
}

/// Does the name (lower case), or one of its words, start with `wanted`?
fn matches_name(name: &str, wanted: &str) -> bool {
    name.starts_with(wanted)
        || name
            .split(|c: char| c.is_whitespace() || c == '-' || c == '(')
            .any(|word| word.starts_with(wanted))
}

/// Who is in a post: its author and the first few hundred commenters.
pub fn people_in_post(
    store: &JournalStore,
    post: &Id,
    now: u64,
) -> Result<BTreeSet<Id>, DaemonError> {
    let index = store.index();
    let mut found = BTreeSet::new();
    if let Some(row) = index.post_row(post)? {
        found.insert(row.author);
    }
    let page = Page {
        skip: 0,
        count: LOOK_AT_COMMENTS,
    };
    for row in index.comment_rows(post, now, page)? {
        found.insert(row.author);
    }
    Ok(found)
}
