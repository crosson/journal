// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! `journal demo`: a fake journal to browse in the app.

mod common;

use common::{journal, person};
use journal_core::journal::Status;
use journal_daemon::mutes::Muted;
use journal_daemon::read::{self, Sort};
use journal_daemon::sign::now_ms;
use journal_daemon::{Home, journals};
use journal_store::IdentityStore;

#[test]
fn the_demo_fills_a_journal_to_browse() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = person(&dir, "alice");
    let printed = journal(&path, &["demo"]).unwrap();
    assert!(printed.starts_with("Made 'Demo': 80 posts"), "{printed}");
    let home = Home::at(path.clone());
    let open = journals::open(&home, "Demo").unwrap();
    let store = &open.store;
    let topics = read::topics(store).unwrap();
    let titles: Vec<&str> = topics.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Admin", "General", "Builds", "Help", "Off topic"]);

    // General has more than a page, with a pinned post and a hidden one.
    let general = read::posts(
        store,
        Some(&topics[1].id),
        Sort::LatestActivity,
        0,
        &Muted::default(),
        now_ms(),
    );
    let general = general.unwrap();
    assert!(general.more, "General fills more than a page");
    assert_eq!(general.pinned.len(), 1);
    let every = read::posts(
        store,
        None,
        Sort::LatestActivity,
        0,
        &Muted::default(),
        now_ms(),
    )
    .unwrap();
    let hidden = every.posts.iter().filter(|p| p.note.is_some()).count();
    assert!(hidden >= 1, "one post is hidden");
    assert!(every.posts.iter().any(|p| p.locked), "one post is locked");
    assert!(every.posts.iter().any(|p| p.stars > 0));

    // Many people wrote, and comments quote each other.
    let view = store.view();
    let authors: std::collections::BTreeSet<_> = view.posts.iter().map(|p| p.author).collect();
    assert!(authors.len() >= 4, "{} authors", authors.len());
    assert!(view.comments.iter().any(|c| !c.quotes.is_empty()));
    assert!(view.comments.iter().any(|c| c.status == Status::Deleted));

    // Four of the five made-up people gave themselves names.
    let names = IdentityStore::open(&home.identities_dir()).unwrap();
    let named = names.profiles().unwrap();
    let sams = named
        .values()
        .filter(|p| p.display_name.as_deref() == Some("Sam"));
    assert_eq!((named.len(), sams.count()), (4, 2));

    // A long debate, with mentions that show as names.
    let debate = view
        .posts
        .iter()
        .find(|p| p.title.starts_with("Is 5.8 GHz"))
        .unwrap();
    let detail = read::post(store, &debate.id).unwrap();
    assert_eq!(detail.mentions.len(), 2);
    let html = detail.html.unwrap();
    assert!(html.contains(r#"data-mention="2""#), "{html}");
    assert!(html.contains("<table>") && html.contains("href=\"https://en.wikipedia.org"));
    let replies = read::comments(store, &debate.id, 0, now_ms()).unwrap();
    assert_eq!(replies.comments.len(), 10);
    assert!(
        replies.comments.iter().all(|c| c.html.is_some()),
        "all shown"
    );
    assert!(replies.comments.iter().any(|c| c.mentions.len() == 2));
    assert!(replies.comments.iter().any(|c| !c.quotes.is_empty()));

    // Spread over a month, all in the past.
    let now = now_ms();
    let oldest = view.posts.iter().map(|p| p.time).min().unwrap();
    let newest = view.posts.iter().map(|p| p.time).max().unwrap();
    assert!(newest < now);
    assert!(
        now - oldest > 20 * 24 * 60 * 60 * 1000,
        "a few weeks of posts"
    );
}

#[test]
fn the_demo_needs_a_set_up_home() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nobody");
    assert!(journal(&path, &["demo"]).is_err());
}
