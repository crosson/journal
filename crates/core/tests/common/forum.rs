//! A busy random forum for tests that compare quick checks with full ones.

use journal_core::journal::PostRights;
use journal_core::{Id, SignedEnvelope};

use super::journal::*;

/// A tiny random number maker, so each run is the same.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % below
    }
}

/// A busy forum: posts, comments, stars, hides, deletes, and now and then a
/// member removed, a mod removed, someone leaving, or a stolen key forking.
/// People build on random recent entries, so much happens concurrently.
pub fn busy_forum(seed: u64, n: usize) -> Journal {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let mut last = topic;
    for (i, who) in [CAROL, DAVE, ERIN, MALLORY].iter().enumerate() {
        let k = i as u8 + 1;
        let invite = journal.add(ALICE, &new_invite(k, 1), &[last]);
        last = journal.add(*who, &admit_with(journal.id(), invite, k, *who), &[invite]);
    }
    last = journal.add(ALICE, &grant_mod(CAROL), &[last]);
    let everyone = [ALICE, BOB, CAROL, DAVE, ERIN, MALLORY];
    let mut dice = Dice(seed);
    let mut placed = vec![last];
    let mut posts: Vec<Id> = vec![];
    for i in 0..n {
        let who = everyone[dice.roll(everyone.len())];
        let back = placed.len().min(6);
        let mut parents = vec![placed[placed.len() - 1 - dice.roll(back)]];
        let add_parent = |p: Id, parents: &mut Vec<Id>| {
            if !parents.contains(&p) {
                parents.push(p);
            }
        };
        let post = (!posts.is_empty()).then(|| posts[dice.roll(posts.len())]);
        let id = match (dice.roll(40), post) {
            (0, _) => journal.add(
                ALICE,
                &revoke_member(everyone[3 + dice.roll(3)], false),
                &parents,
            ),
            (1, _) => journal.add(BOB, &remove_mod(CAROL), &parents),
            (2, _) => journal.add(everyone[2 + dice.roll(4)], &leave(), &parents),
            (3, _) => fork(&mut journal, &mut dice, &parents, i),
            (4..=6, Some(post)) => {
                add_parent(post, &mut parents);
                let mod_person = [ALICE, CAROL][dice.roll(2)];
                journal.add(mod_person, &hide(post, true), &parents)
            }
            (7, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add(who, &delete(post), &parents)
            }
            (8..=11, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add(who, &star(post, true), &parents)
            }
            (12..=23, Some(post)) => {
                add_parent(post, &mut parents);
                journal.add_with_words(who, &comment(post), &parents, &i.to_string())
            }
            _ => {
                let id = journal.add_with_words(who, &new_post(topic), &parents, &i.to_string());
                posts.push(id);
                id
            }
        };
        placed.push(id);
    }
    journal
}

/// Two entries with one number from one of Dave's devices.
fn fork(journal: &mut Journal, dice: &mut Dice, parents: &[Id], i: usize) -> Id {
    let key = DAVE.key();
    let mine: Vec<&SignedEnvelope> = journal
        .entries
        .iter()
        .filter(|e| e.envelope.signer == key.public_key())
        .collect();
    let topic = journal.entries[1].id;
    let Some(last) = mine
        .iter()
        .max_by_key(|e| e.envelope.seq)
        .map(|e| (e.id, e.envelope.seq))
    else {
        return journal.add(DAVE, &new_post(topic), parents);
    };
    let (prev, seq) = if dice.roll(2) == 0 {
        last
    } else {
        (last.0, last.1)
    };
    let mut with_prev = parents.to_vec();
    if !with_prev.contains(&prev) {
        with_prev.push(prev);
    }
    let words = format!("fork {i}");
    let facts = new_post(topic);
    let content = words_for(&facts, &words);
    journal.add_custom_with_content(DAVE, &key, &facts, &with_prev, (seq, Some(prev)), content)
}
