#![no_main]
#![forbid(unsafe_code)]

//! People acting as attackers, members and an outsider alike. Each entry is
//! signed with that person's real key, but what it does, who or what it
//! points at, its parents, its chain and its words come from the fuzzer.
//! Any order must give the same journal, and the fast checker must agree
//! with the full check.

#[allow(dead_code, clippy::all)]
#[path = "../../crates/core/tests/common/mod.rs"]
mod common;

use common::identity::shuffled;
use common::journal::*;
use common::same::{assert_same_meaning, checker_fed};
use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::journal::{JournalFacts, PostRights, Role, Sweep, build_journal};
use libfuzzer_sys::arbitrary::{Result, Unstructured};
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

/// Kept under `DEVICES`: each entry may use up one of Alice's devices.
const MOST_ENTRIES: usize = 40;
/// Signing everyone's identity logs is slow, so the forum is made once.
static START: OnceLock<(Journal, Vec<Id>)> = OnceLock::new();
const PEOPLE: [Person; 6] = [ALICE, BOB, CAROL, DAVE, MALLORY, ERIN];

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let (mut journal, mut ids) = START.get_or_init(start).clone();
    for _ in 0..MOST_ENTRIES {
        if u.is_empty() || add_one(&mut u, &mut journal, &mut ids).is_err() {
            break;
        }
    }
    let seed = u.arbitrary::<u64>().unwrap_or(0);
    check(&journal, seed);
});

/// The same small forum the core tests use.
fn start() -> (Journal, Vec<Id>) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    for (i, who) in [CAROL, DAVE, MALLORY].iter().enumerate() {
        let k = i as u8 + 1;
        let invite = journal.add(ALICE, &new_invite(k, 1), &[last]);
        last = journal.add(*who, &admit_with(journal.id(), invite, k, *who), &[invite]);
    }
    journal.add(ALICE, &grant_mod(CAROL), &[last]);
    let ids = journal.entries.iter().map(|e| e.id).collect();
    (journal, ids)
}

fn add_one(u: &mut Unstructured, journal: &mut Journal, ids: &mut Vec<Id>) -> Result<()> {
    let who = *u.choose(&PEOPLE)?;
    let mut parents = vec![*u.choose(ids)?];
    if u.ratio(1, 3)? {
        let more = *u.choose(ids)?;
        if !parents.contains(&more) {
            parents.push(more);
        }
    }
    let facts = facts(u, journal, ids)?;
    let id = match u.int_in_range(0..=5)? {
        // A device chaining on its own earlier entries.
        0 => journal.add_with_key(who, &who.key(), &facts, &parents),
        // A forked or broken chain.
        1 => {
            // Envelopes with seq 0 and a prev (or the reverse) can't be signed.
            let seq = u64::from(u.int_in_range(0..=4u8)?);
            let prev = if seq == 0 {
                None
            } else {
                Some(*u.choose(ids)?)
            };
            journal.add_custom(who, &who.key(), &facts, &parents, seq, prev)
        }
        // Bad words, or words that never arrive.
        2 => journal.add_with_content(who, &facts, &parents, odd_words(u)?),
        3 => {
            let id = journal.add(who, &facts, &parents);
            if journal
                .entries
                .last()
                .is_some_and(|e| e.envelope.body_hash.is_some())
            {
                journal.drop_body(id);
            }
            id
        }
        _ => journal.add(who, &facts, &parents),
    };
    ids.push(id);
    Ok(())
}

/// Any action, aimed at any entry or person: right or wrong.
fn facts(u: &mut Unstructured, journal: &Journal, ids: &[Id]) -> Result<JournalFacts> {
    let target = *u.choose(ids)?;
    let other = *u.choose(ids)?;
    let person = *u.choose(&PEOPLE)?;
    let on: bool = u.arbitrary()?;
    let n = u.int_in_range(1..=6u8)?;
    let rights = if on {
        PostRights::Members
    } else {
        PostRights::Mods
    };
    let sweep = *u.choose(&[Sweep::None, Sweep::Hide, Sweep::Prune])?;
    let role = if on { Role::Mod } else { Role::Admin };
    let facts = match u.int_in_range(0..=29)? {
        0..=3 => new_post(target),
        4..=6 => comment(target),
        7 => edit(target),
        8 => star(target, on),
        9 => delete(target),
        10 => hide(target, on),
        11 => prune(target),
        12 => pin(target, Some(u16::from(n))),
        13 => lock(target, on),
        14 => move_post(target, other),
        15 => approve(target),
        16 => new_topic(rights),
        17 => update_topic(target, Some(rights), Some(on)),
        18 => new_invite(n, u16::from(n)),
        19 => admit_with(journal.id(), target, n, person),
        20 => join_request(),
        21 => revoke_member(person, on),
        22 => leave(),
        23 => leave_and_delete(),
        24 => revoke_invite(target, None),
        25 => grant_mod(person),
        26 => remove_mod(person),
        27 => step_down(person, role),
        28 => revoke_with_sweep(person, sweep, on),
        _ => set_probation(u16::from(n)),
    };
    Ok(facts)
}

/// Words that may not fit the entry: none at all, a key it doesn't use, a
/// value of the wrong kind, or text longer than any title or note allows.
/// All stay under the size cap, which is checked before the rules run.
fn odd_words(u: &mut Unstructured) -> Result<Value> {
    let words = match u.int_in_range(0..=3)? {
        0 => Value::Map(vec![]),
        1 => Value::Map(vec![(Value::Uint(0), Value::Bool(true))]),
        2 => Value::Map(vec![(Value::Uint(u.int_in_range(0..=9)?), Value::Uint(7))]),
        _ => Value::Map(vec![(Value::Uint(0), Value::Text("x".repeat(600)))]),
    };
    Ok(words)
}

/// Every order gives one answer, and the checker agrees with it.
fn check(journal: &Journal, seed: u64) {
    let want = build_journal(
        &journal.id(),
        &journal.entries,
        &journal.bodies,
        &journal.identities,
    )
    .expect("a journal with a good genesis always builds");
    let order = shuffled(&journal.entries, seed);
    let again = build_journal(&journal.id(), &order, &journal.bodies, &journal.identities)
        .expect("same entries, other order");
    assert_eq!(again, want, "shuffled with seed {seed}");
    let mut reversed = journal.entries.clone();
    reversed.reverse();
    let fast = checker_fed(journal, &reversed);
    assert_same_meaning(&fast, &want, "checker, newest first");
    let fast = checker_fed(journal, &order);
    assert_same_meaning(&fast, &want, &format!("checker, seed {seed}"));
}
