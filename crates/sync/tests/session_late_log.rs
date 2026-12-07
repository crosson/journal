// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! It never matters whether an entry or its author's newer log came first
//! (SPEC §9, §14.4).

#[path = "../../core/tests/common/mod.rs"]
mod common;
#[path = "support/peers.rs"]
mod peers;

use common::journal::*;
use journal_core::identity::{Action, DeviceKind};
use journal_core::journal::PostRights;
use journal_core::{Id, SecretKey, SignedEnvelope};
use journal_store::Verdict;
use journal_sync::session::Local;
use journal_sync::wire::Message;
use peers::*;

/// Alice's log with a newly paired browser in it.
fn newer_log(key: &SecretKey) -> Vec<SignedEnvelope> {
    let mut cert = ALICE.cert(DeviceKind::Web, &[Action::Post]);
    cert.device_pub = key.public_key();
    ALICE.log_plus(&[cert])
}

/// Read what is in the identity folder.
fn load(local: &mut Local) {
    local.identities = local.identity_store.load_all().unwrap();
}

/// A peer with the newer log and a post from that browser, one with only
/// the old log, and the post.
fn newer_and_older(dir: &std::path::Path) -> (Journal, Local, Local, Id) {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    let key = SecretKey::from_bytes(&[0x77; 32]);
    let post = journal.add_with_key(ALICE, &key, &new_post(topic), &[topic]);
    let entries = &journal.entries[1..];
    let mut newer = peer(&journal, &entries[..1], &[ALICE], &dir.join("newer"));
    newer.identity_store.add_many(&newer_log(&key)).unwrap();
    load(&mut newer);
    let bodies: Vec<Vec<u8>> = journal.bodies.values().cloned().collect();
    let added = newer.store.add_batch(entries, &bodies, &newer.identities);
    assert_eq!(added.unwrap().entries[1], Verdict::Accepted);
    let older = peer(&journal, &entries[..1], &[ALICE], &dir.join("older"));
    (journal, newer, older, post)
}

fn has_post(local: &Local, post: &Id) -> bool {
    local.store.state().accepted.contains_key(post)
}

#[test]
fn a_post_that_came_before_its_cert_is_taken_in_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut newer, mut older, post) = newer_and_older(dir.path());
    let early = journal.entries.last().unwrap();
    let verdict = older.store.add_entry(early, &older.identities).unwrap();
    assert!(matches!(verdict, Verdict::Refused(_)), "{verdict:?}");
    run(&mut older, &mut newer, |_, _| {}).unwrap();
    assert!(has_post(&older, &post));
    assert!(older.store.refused().is_empty());
}

/// All journals share one identity folder. Here another journal's sync
/// saved the newer log, so ours is on disk but not yet read.
#[test]
fn a_log_another_journal_saved_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut newer, mut older, post) = newer_and_older(dir.path());
    let key = SecretKey::from_bytes(&[0x77; 32]);
    older.identity_store.add_many(&newer_log(&key)).unwrap();
    run(&mut older, &mut newer, |_, _| {}).unwrap();
    assert!(has_post(&older, &post));
}

/// The same, when ours had never read any log of that author.
#[test]
fn an_author_another_journal_met_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::without_probation();
    let invite = journal.add_on_genesis(ALICE, &new_invite(1, 1));
    let admit = admit_with(journal.id(), invite, 1, CAROL);
    let carol = journal.add(CAROL, &admit, &[invite]);
    let entries = &journal.entries[1..];
    let both = [ALICE, CAROL];
    let mut full = peer(&journal, entries, &both, &dir.path().join("full"));
    let mut plain = peer(&journal, &[], &[ALICE], &dir.path().join("plain"));
    plain.identity_store.add_many(&CAROL.log()).unwrap();
    run(&mut plain, &mut full, |_, _| {}).unwrap();
    assert!(has_post(&plain, &carol));
}

/// A peer that names an old head can't take our newer log away.
#[test]
fn old_heads_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut newer, mut older, post) = newer_and_older(dir.path());
    let before = newer.identities[&ALICE.id()].head;
    let mut heads = 0;
    run(&mut newer, &mut older, |_, message| {
        heads += usize::from(matches!(message, Message::LogHeads { .. }));
    })
    .unwrap();
    assert!(heads > 0);
    assert_eq!(newer.identities[&ALICE.id()].head, before);
    assert!(has_post(&newer, &post) && has_post(&older, &post));
}

/// Make every saved log in this folder unreadable.
fn spoil_logs(dir: &std::path::Path) {
    for item in std::fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.extension().is_some_and(|e| e == "jrnl") {
            std::fs::write(&path, b"not a log").unwrap();
        }
    }
}

/// Heads that match what we read need no look at the log files. Reading
/// them for every member on every sync made each sync take seconds.
#[test]
fn matching_heads_read_no_log_files() {
    let dir = tempfile::tempdir().unwrap();
    let journal = small_journal();
    let entries = &journal.entries[1..];
    let mut one = peer(&journal, entries, &[ALICE, BOB], &dir.path().join("one"));
    let mut two = peer(&journal, entries, &[ALICE, BOB], &dir.path().join("two"));
    spoil_logs(&dir.path().join("one/identities"));
    spoil_logs(&dir.path().join("two/identities"));
    let mut heads = 0;
    run(&mut one, &mut two, |_, message| {
        heads += usize::from(matches!(message, Message::LogHeads { .. }));
    })
    .unwrap();
    assert!(heads > 0, "heads were sent");
}

/// A journal with a topic and a post, by members whose logs both hold.
fn small_journal() -> Journal {
    let mut journal = Journal::without_probation();
    let topic = journal.add_on_genesis(ALICE, &new_topic(PostRights::Members));
    journal.add_with_words(ALICE, &new_post(topic), &[topic], "hello");
    journal
}
