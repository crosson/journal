// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Finding people to mention as you type (SPEC §12.1).

use std::collections::BTreeSet;
use std::time::Instant;

use journal_core::Id;
use journal_daemon::people_search::{Candidate, MAX_FOUND, find_people};
use journal_daemon::petnames::Petnames;
use journal_daemon::read::name_of;

fn person(seed: &str, own: Option<&str>) -> Candidate {
    let id = Id::hash_of(seed.as_bytes());
    Candidate::new(id, name_of(&id), own.map(str::to_string))
}

fn ids(found: &[journal_daemon::people_search::Found]) -> Vec<Id> {
    found.iter().map(|f| f.id).collect()
}

#[test]
fn names_match_from_the_start_of_a_word() {
    let sam = person("sam", Some("Sam"));
    let rita = person("rita", Some("Rita Lopez"));
    let quiet = person("quiet", None);
    let all = [sam.clone(), rita.clone(), quiet.clone()];
    let none = BTreeSet::new();
    let me = Id::hash_of(b"me");
    let pets = Petnames::default();
    assert_eq!(ids(&find_people(&all, &pets, "sa", &none, &me)), [sam.id]);
    assert_eq!(ids(&find_people(&all, &pets, "lop", &none, &me)), [rita.id]);
    assert_eq!(ids(&find_people(&all, &pets, "LOP", &none, &me)), [rita.id]);
    let tilde = &quiet.tilde[1..4];
    assert!(ids(&find_people(&all, &pets, tilde, &none, &me)).contains(&quiet.id));
    assert!(find_people(&all, &pets, "zzz", &none, &me).is_empty());
    assert!(
        find_people(&all, &pets, "am", &none, &me).is_empty(),
        "not mid-word"
    );
}

#[test]
fn your_petnames_find_people_and_come_first() {
    let sam = person("sam", Some("Sam"));
    let other_sam = person("sam2", Some("Sam"));
    let all = [other_sam.clone(), sam.clone()];
    let mut pets = Petnames::default();
    pets.set(&sam.id, "Sam from the track").unwrap();
    let none = BTreeSet::new();
    let me = Id::hash_of(b"me");
    assert_eq!(
        ids(&find_people(&all, &pets, "track", &none, &me)),
        [sam.id]
    );
    assert_eq!(
        ids(&find_people(&all, &pets, "sam", &none, &me)),
        [sam.id, other_sam.id]
    );
    let in_post = BTreeSet::from([other_sam.id]);
    assert_eq!(
        ids(&find_people(&all, &pets, "sam", &in_post, &me)),
        [other_sam.id, sam.id],
        "people in this post come first"
    );
}

#[test]
fn you_never_find_yourself_and_at_most_eight_come_back() {
    let all: Vec<Candidate> = (0..30)
        .map(|n| person(&format!("p{n}"), Some("Pat")))
        .collect();
    let me = all[0].id;
    let found = find_people(&all, &Petnames::default(), "pat", &BTreeSet::new(), &me);
    assert_eq!(found.len(), MAX_FOUND);
    assert!(!ids(&found).contains(&me));
}

#[test]
fn a_keystroke_is_quick_with_fifty_thousand_members() {
    let all: Vec<Candidate> = (0..50_000)
        .map(|n| person(&format!("p{n}"), (n % 3 == 0).then_some("Sam Jones")))
        .collect();
    let me = Id::hash_of(b"me");
    let pets = Petnames::default();
    let none = BTreeSet::new();
    for query in ["", "s", "sam", "jo", "zz"] {
        let start = Instant::now();
        let found = find_people(&all, &pets, query, &none, &me);
        let took = start.elapsed();
        println!("query {query:?}: {} found in {took:?}", found.len());
        // Generous, so a slow test machine in debug mode still passes.
        assert!(took.as_millis() < 500, "{query:?} took {took:?}");
    }
}
