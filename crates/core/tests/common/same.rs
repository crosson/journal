//! Checking that two journal states mean the same, and that the
//! incremental checker agrees with a full check.

use std::collections::BTreeSet;

use journal_core::journal::{JournalChecker, JournalState, Past};
use journal_core::{Id, SignedEnvelope};

use super::journal::Journal;

/// Which placed entries a past holds. Lane numbers may differ between a
/// full check and the checker, so pasts are compared this way.
pub fn holds(state: &JournalState, past: &Past) -> BTreeSet<Id> {
    state
        .accepted
        .keys()
        .chain(state.links.keys())
        .filter(|id| state.in_past(past, id))
        .copied()
        .collect()
}

pub fn short(id: &Id) -> String {
    id.digest()[..3]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn status(state: &JournalState, id: &Id) -> String {
    if let Some(entry) = state.accepted.get(id) {
        return format!("accepted {:?}", entry.facts)
            .chars()
            .take(60)
            .collect();
    }
    if state.links.contains_key(id) {
        return "void".into();
    }
    if let Some((_, error)) = state.rejected.iter().find(|(r, _)| r == id) {
        return format!("rejected {error:?}");
    }
    "waiting".into()
}

pub fn assert_same_meaning(fast: &JournalState, full: &JournalState, step: &str) {
    let ids = |s: &JournalState| s.accepted.keys().copied().collect::<BTreeSet<_>>();
    let odd: Vec<String> = ids(fast)
        .symmetric_difference(&ids(full))
        .map(|id| {
            format!(
                "{} fast={} full={}",
                short(id),
                status(fast, id),
                status(full, id)
            )
        })
        .collect();
    assert!(odd.is_empty(), "{step}: accepted differ: {odd:?}");
    let links = |s: &JournalState| s.links.keys().copied().collect::<BTreeSet<_>>();
    let odd: Vec<String> = links(fast)
        .symmetric_difference(&links(full))
        .map(|id| {
            format!(
                "{} fast={} full={}",
                short(id),
                status(fast, id),
                status(full, id)
            )
        })
        .collect();
    assert!(odd.is_empty(), "{step}: links differ: {odd:?}");
    assert_eq!(fast.rejected, full.rejected, "{step}: rejected");
    let a: BTreeSet<Id> = fast.not_placed.iter().copied().collect();
    let b: BTreeSet<Id> = full.not_placed.iter().copied().collect();
    let odd: Vec<String> = a
        .symmetric_difference(&b)
        .map(|id| {
            format!(
                "{} fast={} full={}",
                short(id),
                status(fast, id),
                status(full, id)
            )
        })
        .collect();
    assert!(odd.is_empty(), "{step}: not placed differ: {odd:?}");
    let dups = |v: &Vec<Id>| {
        v.windows(2)
            .filter(|w| w[0] == w[1])
            .map(|w| format!("{} {}", short(&w[0]), status(fast, &w[0])))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        fast.not_placed,
        full.not_placed,
        "{step}: not placed, repeats fast={:?} full={:?} missing fast={:?}",
        dups(&fast.not_placed),
        dups(&full.not_placed),
        fast.missing_bodies.iter().map(short).collect::<Vec<_>>()
    );
    assert_eq!(fast.missing_bodies, full.missing_bodies, "{step}: missing");
    assert_eq!(fast.forks, full.forks, "{step}: forks");
    assert_eq!(fast.bad_bodies, full.bad_bodies, "{step}: bad bodies");
    assert_eq!(fast.needs_newer, full.needs_newer, "{step}: newer");
    assert_eq!(fast.admits, full.admits, "{step}: admits");
    assert_eq!(fast.removals, full.removals, "{step}: removals");
    assert_eq!(fast.quorum_digests, full.quorum_digests, "{step}: quorum");
    assert_eq!(
        fast.posts_without_approval, full.posts_without_approval,
        "{step}: posts without approval"
    );
    assert_eq!(fast.held_when_made, full.held_when_made, "{step}: held");
    assert_eq!(fast.signed, full.signed, "{step}: signed");
    assert_eq!(fast.pointing_at, full.pointing_at, "{step}: pointing at");
    assert_eq!(fast.by_type, full.by_type, "{step}: by type");
    assert_eq!(
        fast.posts_by_author, full.posts_by_author,
        "{step}: posts by author"
    );
    for (id, entry) in &full.accepted {
        let mine = &fast.accepted[id];
        assert_eq!(
            (mine.author, &mine.facts),
            (entry.author, &entry.facts),
            "{step}"
        );
        assert_eq!(
            holds(fast, &mine.past),
            holds(full, &entry.past),
            "{step}: past of {id:?}"
        );
        // A fork's inherited entries have none: nothing in it builds on them.
        assert_eq!(
            fast.settings_after.get(id).map(|s| &s.settings),
            full.settings_after.get(id).map(|s| &s.settings),
            "{step}: settings after {id:?}"
        );
    }
    for (id, past) in &full.links {
        assert_eq!(
            holds(fast, &fast.links[id]),
            holds(full, past),
            "{step}: link {id:?}"
        );
    }
    assert_eq!(fast.current(), full.current(), "{step}: settings now");
}

/// Feed a journal's entries to a checker one at a time, in this order.
pub fn checker_fed(journal: &Journal, order: &[SignedEnvelope]) -> JournalState {
    // A fork starts with what it inherited, and a successor with its
    // snapshot and carried entries, like a store would.
    let start: Vec<SignedEnvelope> = journal
        .entries
        .iter()
        .filter(|e| {
            e.id == journal.id()
                || e.envelope.log != Some(journal.id())
                || e.envelope.entry_type == "journal.snapshot"
        })
        .cloned()
        .collect();
    let mut checker =
        JournalChecker::new(&journal.id(), &start, &journal.bodies, &journal.identities).unwrap();
    let started: Vec<_> = start.iter().map(|e| e.id).collect();
    for entry in order.iter().filter(|e| !started.contains(&e.id)) {
        checker
            .add(
                std::slice::from_ref(entry),
                &[],
                &journal.bodies,
                &journal.identities,
            )
            .unwrap();
    }
    checker.state().clone()
}
