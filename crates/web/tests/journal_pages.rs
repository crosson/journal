// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A journal's page and its topics' pages.

mod support;

use std::sync::Arc;

use journal_core::Id;
use journal_core::journal::{PostRights, ReasonCode};
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals::OpenJournal;
use journal_daemon::write::writer_for;
use journal_daemon::{content, moderate, topics};
use journal_web::pages::Site;
use support::{ask, has_status, home, new_journal, shown, site, tick};
use tempfile::TempDir;

fn topic(open: &mut OpenJournal, title: &str) -> Id {
    let rights = PostRights::Members;
    topics::create_topic(&mut open.writer(), title, "About it", rights).unwrap()
}

fn post(open: &mut OpenJournal, topic: &Id, title: &str) -> Id {
    tick();
    content::post(&mut open.writer(), topic, title, "words", &[]).unwrap()
}

/// A site with one journal, "Club", filled by `fill`.
fn club(path: &str, fill: impl FnOnce(&mut OpenJournal)) -> (TempDir, Arc<Site>, String) {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let mut open = new_journal(&home, "Club", "Small <b>drones</b>.");
    fill(&mut open);
    let journal = shown(&home, "Club", open);
    let address = format!("{path}/j/{}", id_to_hex(&journal.id));
    (dir, site(path, vec![journal]), address)
}

/// The words come in this order, each once or more.
fn in_order(answer: &str, words: &[&str]) {
    let places: Vec<usize> = words
        .iter()
        .map(|w| answer.find(w).unwrap_or_else(|| panic!("no {w}: {answer}")))
        .collect();
    assert!(places.is_sorted(), "{words:?} at {places:?}");
}

#[tokio::test]
async fn the_journal_page_shows_topics_and_posts_as_plain_text() {
    let (_dir, site, club) = club("/forum", |open| {
        let news = topic(open, "News & <i>Views</i>");
        post(open, &news, "Hello <script>alert(1)</script>");
    });
    let answer = ask(&site, &format!("GET {club}")).await;
    assert!(has_status(&answer, 200), "{answer}");
    assert!(answer.contains("Small &lt;b&gt;drones&lt;/b&gt;."));
    assert!(answer.contains("News &amp; &lt;i&gt;Views&lt;/i&gt;"));
    assert!(answer.contains("Hello &lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(answer.contains("just now"));
    assert!(!answer.contains("<script") && !answer.contains("<i>"));
    assert!(
        answer.contains(&format!("href=\"{club}/t/")),
        "the path is in links"
    );

    let front = ask(&site, "GET /forum/").await;
    assert!(front.contains(&format!("href=\"{club}\"")), "{front}");
}

#[tokio::test]
async fn a_topic_page_shows_only_its_posts() {
    let mut ids = Vec::new();
    let (_dir, site, club) = club("", |open| {
        let planes = topic(open, "Planes");
        let boats = topic(open, "Boats");
        post(open, &planes, "A glider");
        post(open, &boats, "A yacht");
        ids = vec![planes, boats];
    });
    let all = ask(&site, &format!("GET {club}")).await;
    assert!(all.contains("A glider") && all.contains("A yacht"));
    let planes = ask(&site, &format!("GET {club}/t/{}", id_to_hex(&ids[0]))).await;
    assert!(planes.contains("A glider") && !planes.contains("A yacht"));
    assert!(planes.contains("<title>Planes</title>"));
    assert!(planes.contains("aria-current=\"page\">Planes<"));
}

#[tokio::test]
async fn posts_come_in_the_order_asked_for() {
    let (_dir, site, club) = club("", |open| {
        let topic = topic(open, "Talk");
        let first = post(open, &topic, "First");
        let second = post(open, &topic, "Second");
        post(open, &topic, "Third");
        for _ in 0..2 {
            tick();
            content::comment(&mut open.writer(), &second, "hm", &[], &[]).unwrap();
        }
        tick();
        content::comment(&mut open.writer(), &first, "hm", &[], &[]).unwrap();
        content::star(&mut open.writer(), &first, true).unwrap();
    });
    let newest = ask(&site, &format!("GET {club}?sort=newest")).await;
    in_order(&newest, &["Third", "Second", "First"]);
    let latest = ask(&site, &format!("GET {club}")).await;
    in_order(&latest, &["First", "Second", "Third"]);
    let comments = ask(&site, &format!("GET {club}?sort=comments")).await;
    in_order(
        &comments,
        &["Second", "2 comments", "First", "1 comment", "Third"],
    );
    let stars = ask(&site, &format!("GET {club}?sort=stars-all")).await;
    in_order(&stars, &["First", "★ 1", "Third"]);
    let odd = ask(&site, &format!("GET {club}?sort=%22%3E&start=x")).await;
    assert!(has_status(&odd, 200) && !odd.contains("%22"));
}

#[tokio::test]
async fn long_lists_come_in_pages() {
    let (_dir, site, club) = club("", |open| {
        let topic = topic(open, "Talk");
        for n in 0..51 {
            post(open, &topic, &format!("Post {n:02}."));
        }
        let pinned = post(open, &topic, "On top");
        moderate::pin(&mut open.writer(), &pinned, Some(ReasonCode::OffTopic)).unwrap();
    });
    let first = ask(&site, &format!("GET {club}?sort=newest")).await;
    in_order(&first, &["On top", "Pinned", "Post 50.", "Post 01."]);
    assert!(!first.contains("Post 00.") && !first.contains("First page"));
    let next = "?sort=newest&amp;start=50\">More posts";
    assert!(first.contains(next), "{first}");

    let second = ask(&site, &format!("GET {club}?sort=newest&start=50")).await;
    assert!(second.contains("Post 00.") && !second.contains("Post 01."));
    assert!(!second.contains("More posts") && second.contains("First page"));
    assert!(!second.contains("On top"), "pinned only on the first page");

    let end = ask(&site, &format!("GET {club}?start={}", u32::MAX)).await;
    assert!(has_status(&end, 200) && end.contains("No posts here."));
}

#[tokio::test]
async fn hidden_and_deleted_titles_stay_off_the_page() {
    let (_dir, site, club) = club("", |open| {
        let topic = topic(open, "Talk");
        let rude = post(open, &topic, "Rude title");
        moderate::hide(&mut open.writer(), &rude, ReasonCode::OffTopic).unwrap();
        let oops = post(open, &topic, "Oops title");
        content::delete(&mut open.writer(), &oops).unwrap();
    });
    let answer = ask(&site, &format!("GET {club}")).await;
    assert!(!answer.contains("Rude title") && !answer.contains("Oops title"));
    assert!(answer.contains("Hidden by <span") && answer.contains("off topic"));
    assert!(!answer.contains("Deleted"), "it drops out of the list");
}

#[tokio::test]
async fn new_posts_show_at_once() {
    let (_dir, site, club) = club("", |open| {
        topic(open, "Talk");
    });
    let before = ask(&site, &format!("GET {club}")).await;
    assert!(before.contains("No posts here."));
    {
        let shared = site.journals()[0].local.clone();
        let mut local = shared.lock().unwrap();
        let talk = journal_daemon::read::topics(&local.store).unwrap()[0].id;
        let mut writer = writer_for(&mut local).unwrap();
        content::post(&mut writer, &talk, "Fresh", "words", &[]).unwrap();
    }
    let after = ask(&site, &format!("GET {club}")).await;
    assert!(after.contains("Fresh"));
}

#[tokio::test]
async fn what_is_not_there_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let mut open = new_journal(&home, "Unlisted", "");
    let unlisted = open.store.id();
    let its_topic = topic(&mut open, "Talk");
    drop(open);
    let (_dir, site, club) = club("", |_| {});
    for address in [
        format!("/j/{}", id_to_hex(&unlisted)),
        format!("/j/{}/t/{}", id_to_hex(&unlisted), id_to_hex(&its_topic)),
        format!("{club}/t/{}", id_to_hex(&its_topic)),
        format!("{club}/t/zz"),
        "/j/zz".to_string(),
        "/j/..%2f..%2fetc".to_string(),
        format!("{club}/nope"),
    ] {
        let answer = ask(&site, &format!("GET {address}")).await;
        assert!(has_status(&answer, 404), "{address}: {answer}");
        assert!(answer.contains("content-security-policy"));
    }
}

#[tokio::test]
async fn a_journal_that_crashed_says_little() {
    let (_dir, site, club) = club("", |_| {});
    let local = site.journals()[0].local.clone();
    let _ = std::thread::spawn(move || {
        let _held = local.lock().unwrap();
        panic!("on purpose");
    })
    .join();
    let answer = ask(&site, &format!("GET {club}")).await;
    assert!(has_status(&answer, 500));
    assert!(answer.contains("Something went wrong") && !answer.contains("crashed"));
}

#[tokio::test]
async fn the_front_page_shows_the_app_link() {
    let mut planes = None;
    let (_dir, site, club) = club("", |open| {
        planes = Some(topic(open, "Planes"));
    });
    let journal = club.trim_start_matches("/j/").to_string();
    let front = ask(&site, &format!("GET {club}")).await;
    let wanted = format!("App link: <code class=\"invite-link\">jrnl:{journal}?");
    assert!(front.contains(&wanted), "{front}");
    let topic = ask(
        &site,
        &format!("GET {club}/t/{}", id_to_hex(&planes.unwrap())),
    )
    .await;
    assert!(!topic.contains("App link"));
}

#[tokio::test]
async fn the_app_link_names_the_site_first() {
    let (_dir, site, club) = club("", |_| {});
    let mut changed = Arc::into_inner(site).unwrap();
    changed.node = Some([9; 32]);
    let site = Arc::new(changed);
    let front = ask(&site, &format!("GET {club}")).await;
    let journal = club.trim_start_matches("/j/");
    let wanted = format!("jrnl:{journal}?peer={}", "09".repeat(32));
    assert!(front.contains(&wanted), "{front}");
    assert_eq!(front.matches(&"09".repeat(32)).count(), 1, "named once");
}
