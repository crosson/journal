// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Searching a journal from its pages.

mod support;

use std::sync::Arc;

use journal_core::Id;
use journal_core::journal::{PostRights, ReasonCode};
use journal_daemon::hex::id_to_hex;
use journal_daemon::journals::OpenJournal;
use journal_daemon::{content, moderate, topics};
use journal_web::pages::Site;
use support::{ask, has_status, home, new_journal, shown, site, tick};
use tempfile::TempDir;

/// A site with one journal, filled by `fill`, which gets a topic.
fn club(fill: impl FnOnce(&mut OpenJournal, &Id)) -> (TempDir, Arc<Site>, String) {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let mut open = new_journal(&home, "Club", "");
    let rights = PostRights::Members;
    let topic = topics::create_topic(&mut open.writer(), "Talk", "", rights).unwrap();
    fill(&mut open, &topic);
    let journal = shown(&home, "Club", open);
    let address = format!("/f/j/{}", id_to_hex(&journal.id));
    (dir, site("/f", vec![journal]), address)
}

fn post(open: &mut OpenJournal, topic: &Id, title: &str, words: &str) -> Id {
    tick();
    content::post(&mut open.writer(), topic, title, words, &[]).unwrap()
}

fn comment(open: &mut OpenJournal, post: &Id, words: &str) -> Id {
    tick();
    content::comment(&mut open.writer(), post, words, &[], &[]).unwrap()
}

async fn search(site: &Arc<Site>, club: &str, query: &str) -> String {
    let answer = ask(site, &format!("GET {club}/search{query}")).await;
    assert!(has_status(&answer, 200), "{answer}");
    assert!(answer.contains("x-robots-tag: noindex"));
    answer
}

#[tokio::test]
async fn finds_posts_and_comments_and_links_to_them() {
    let mut ids = Vec::new();
    let (_dir, site, club) = club(|open, topic| {
        let post = post(
            open,
            topic,
            "Wiring <i>help</i>",
            "Which <b>wire</b> is ground?",
        );
        ids = vec![post, comment(open, &post, "The black wire & the red")];
    });
    let page = search(&site, &club, "?q=WIRE").await;
    assert!(
        page.contains("&lt;b&gt;<mark>wire</mark>&lt;/b&gt;"),
        "{page}"
    );
    assert!(page.contains("black <mark>wire</mark> &amp; the red"));
    assert!(page.contains("Comment on “Wiring &lt;i&gt;help&lt;/i&gt;”"));
    assert!(!page.contains("<i>"));
    let (post, reply) = (id_to_hex(&ids[0]), id_to_hex(&ids[1]));
    assert!(page.contains(&format!("href=\"{club}/p/{post}\"")));
    let link = format!("href=\"{club}/p/{post}?at={reply}#c-{reply}\"");
    assert!(page.contains(&link), "{page}");

    let none = search(&site, &club, "?q=zebra").await;
    assert!(none.contains("Nothing found."));
}

#[tokio::test]
async fn the_search_box_is_on_each_page_and_keeps_the_words() {
    let (_dir, site, club) = club(|_, _| {});
    let front = ask(&site, &format!("GET {club}")).await;
    let form = format!("<form action=\"{club}/search\"");
    assert!(front.contains(&form), "{front}");
    assert!(front.contains("form-action 'self'"));

    let page = search(&site, &club, "?q=%22%3E%3Cscript%3E+x%00y").await;
    let value = "value=\"&quot;&gt;&lt;script&gt; x y\"";
    assert!(page.contains(value), "{page}");
    assert!(!page.contains("<script"));
    let empty = search(&site, &club, "?q=+%20").await;
    assert!(!empty.contains("Nothing found."));
}

#[tokio::test]
async fn odd_words_do_no_harm() {
    let (_dir, site, club) = club(|open, topic| {
        post(open, topic, "Hello", "words");
    });
    for odd in [
        "%22",
        "*",
        "a+OR+b",
        "NEAR(",
        "title%3Ahello",
        "-",
        "%00",
        "%FF",
        "((",
        "^",
    ] {
        search(&site, &club, &format!("?q={odd}")).await;
    }
    search(&site, &club, "?q=words&start=4294967295&order=%27").await;
    search(&site, &club, &format!("?q={}", "a+".repeat(1000))).await;
}

#[tokio::test]
async fn out_of_sight_words_are_not_found() {
    let (_dir, site, club) = club(|open, topic| {
        let rude = post(open, topic, "Rude", "pills here");
        comment(open, &rude, "lol pills");
        let fine = post(open, topic, "Fine", "words");
        let reply = comment(open, &fine, "more pills");
        moderate::hide(&mut open.writer(), &rude, ReasonCode::Spam).unwrap();
        moderate::hide(&mut open.writer(), &reply, ReasonCode::Spam).unwrap();
    });
    let page = search(&site, &club, "?q=pills").await;
    assert!(page.contains("Nothing found."), "{page}");
}

#[tokio::test]
async fn a_reply_to_a_deleted_post_is_found_and_can_be_read() {
    let mut reply = None;
    let (_dir, site, club) = club(|open, topic| {
        let post = post(open, topic, "Gone title", "words");
        reply = Some(comment(open, &post, "a sharp answer"));
        content::delete(&mut open.writer(), &post).unwrap();
    });
    let page = search(&site, &club, "?q=sharp").await;
    assert!(page.contains("Comment on “a post that isn't shown”"));
    let reply = id_to_hex(&reply.unwrap());
    let start = page
        .find(&format!("?at={reply}&amp;thread=1#c-{reply}"))
        .unwrap();
    let link = &page[page[..start].rfind("href=\"").unwrap() + 6..start];
    let post = ask(&site, &format!("GET {link}?at={reply}&thread=1")).await;
    assert!(post.contains("a sharp answer") && !post.contains("Gone title"));
}

#[tokio::test]
async fn results_come_in_order_and_in_pages() {
    let (_dir, site, club) = club(|open, topic| {
        let first = post(open, topic, "First", "one apple");
        for n in 0..51 {
            comment(open, &first, &format!("apple {n:02}."));
        }
        post(open, topic, "Last apple", "x");
    });
    let newest = search(&site, &club, "?q=apple&order=newest").await;
    let last = newest.find("Last apple").unwrap();
    assert!(last < newest.find("</mark> 50.").unwrap());
    assert!(!newest.contains("</mark> 01."));
    let next = "/search?q=apple&amp;order=newest&amp;start=50\"";
    assert!(newest.contains(next), "{newest}");
    let rest = search(&site, &club, "?q=apple&order=newest&start=50").await;
    assert!(rest.contains("</mark> 01.") && rest.contains("</mark> 00."));
    assert!(rest.contains("First page") && !rest.contains("More results"));
    let best = search(&site, &club, "?q=apple").await;
    let first_row = best.find("<li><a class=\"title\"").unwrap();
    assert!(
        best[first_row..].find("Last apple").unwrap() < 400,
        "a title match is best"
    );
}

#[tokio::test]
async fn a_found_comment_opens_on_its_page() {
    let mut ids = Vec::new();
    let (_dir, site, club) = club(|open, topic| {
        let post = post(open, topic, "Long", "words");
        ids.push(post);
        for n in 0..55 {
            ids.push(comment(open, &post, &format!("reply {n:02}.")));
        }
    });
    let last = id_to_hex(ids.last().unwrap());
    let page = ask(
        &site,
        &format!("GET {club}/p/{}?at={last}", id_to_hex(&ids[0])),
    )
    .await;
    assert!(page.contains("reply 54.") && !page.contains("reply 49."));
    assert!(page.contains(&format!("id=\"c-{last}\"")));
    assert!(page.contains("First page"));
}

#[tokio::test]
async fn one_search_runs_at_a_time() {
    let (_dir, site, club) = club(|open, topic| {
        post(open, topic, "Hello", "words");
    });
    let turn = site.searches().try_acquire_owned().unwrap();
    let busy = ask(&site, &format!("GET {club}/search?q=words")).await;
    assert!(has_status(&busy, 503) && busy.contains("Search is busy"));
    assert!(busy.contains("x-robots-tag: noindex"));
    let front = ask(&site, &format!("GET {club}")).await;
    assert!(has_status(&front, 200), "reading still works");
    drop(turn);
    for _ in 0..3 {
        search(&site, &club, "?q=words").await;
    }
}

/// A visitor who hangs up mid-search doesn't let the next one in early.
#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_does_not_give_the_turn_back_early() {
    let (_dir, site, club) = club(|open, topic| {
        post(open, topic, "Hello", "words");
    });
    let local = site.journals()[0].local.clone();
    let held = std::thread::spawn({
        let local = local.clone();
        move || {
            let _held = local.lock().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(600));
        }
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    let wait = std::time::Duration::from_millis(150);
    let first = format!("GET {club}/search?q=words");
    assert!(
        tokio::time::timeout(wait, ask(&site, &first))
            .await
            .is_err()
    );
    let second = ask(&site, &first).await;
    assert!(has_status(&second, 503), "{second}");
    held.join().unwrap();
    for _ in 0..100 {
        if site.searches().available_permits() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    search(&site, &club, "?q=words").await;
}

#[tokio::test]
async fn unknown_journals_are_not_found() {
    let (_dir, site, _) = club(|_, _| {});
    let missing = id_to_hex(&Id::hash_of(b"missing"));
    let answer = ask(&site, &format!("GET /f/j/{missing}/search?q=x")).await;
    assert!(has_status(&answer, 404));
}
