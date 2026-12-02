// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Star, edit, and delete from a paired browser (SPEC §4.4).

mod support;

use std::sync::Arc;

use journal_daemon::hex::{id_to_hex, to_hex};
use journal_web::pages::Site;
use journal_web::settings::Writing;
use serde_json::{Value, json};
use support::writer::*;
use support::*;

fn key() -> String {
    to_hex(browser().public_key().as_bytes())
}

/// Prepare, sign, and hand in. Returns the new entry's ID.
async fn write(site: &Arc<Site>, setup: &Setup, mut ask: Value, last: Option<&str>) -> String {
    ask["key"] = json!(key());
    ask["last"] = json!(last);
    let answer = post_json(site, setup, "prepare", &ask).await;
    assert!(has_status(&answer, 200), "{answer}");
    let prepared = answer_json(&answer);
    let answer = post_json(site, setup, "send", &signed(&prepared)).await;
    assert!(has_status(&answer, 200), "{answer}");
    prepared["id"].as_str().unwrap().to_string()
}

async fn starred(site: &Arc<Site>, setup: &Setup) -> Value {
    let path = format!(
        "GET /j/{}/key/{}?post={}",
        id_to_hex(&setup.journal),
        key(),
        id_to_hex(&setup.post)
    );
    let answer = ask(site, &path).await;
    serde_json::from_str::<Value>(body(&answer)).unwrap()["starred"].clone()
}

async fn post_page(site: &Arc<Site>, setup: &Setup) -> String {
    let path = format!(
        "GET /j/{}/p/{}",
        id_to_hex(&setup.journal),
        id_to_hex(&setup.post)
    );
    ask(site, &path).await
}

#[tokio::test]
async fn a_browser_stars_and_the_key_check_says_so() {
    let setup = setup();
    let site = writing_site(&setup);
    assert_eq!(starred(&site, &setup).await, json!(false));
    let post = id_to_hex(&setup.post);
    let star = write(&site, &setup, json!({ "post": post, "star": true }), None).await;
    assert_eq!(starred(&site, &setup).await, json!(true));
    write(
        &site,
        &setup,
        json!({ "post": post, "star": false }),
        Some(&star),
    )
    .await;
    assert_eq!(starred(&site, &setup).await, json!(false));

    // Without ?post= there is no answer about stars; a bad one is not found.
    let journal = id_to_hex(&setup.journal);
    let plain = ask(&site, &format!("GET /j/{journal}/key/{}", key())).await;
    assert!(plain.contains("\"starred\":null"), "{plain}");
    let odd = ask(&site, &format!("GET /j/{journal}/key/{}?post=zz", key())).await;
    assert!(has_status(&odd, 404), "{odd}");
}

#[tokio::test]
async fn a_browser_edits_and_deletes_its_own_post() {
    let setup = setup();
    let site = writing_site(&setup);
    let post = id_to_hex(&setup.post);
    let edit = json!({ "edit": post, "title": "Better title", "text": "Better words" });
    let edited = write(&site, &setup, edit, None).await;
    let page = post_page(&site, &setup).await;
    assert!(
        page.contains("Better title") && page.contains("Better words"),
        "{page}"
    );

    write(&site, &setup, json!({ "delete": post }), Some(&edited)).await;
    assert!(!post_page(&site, &setup).await.contains("Better words"));
}

#[tokio::test]
async fn odd_requests_are_refused() {
    let setup = setup();
    let site = writing_site(&setup);
    let post = id_to_hex(&setup.post);
    for odd in [
        json!({ "post": post, "star": true, "text": "x" }),
        json!({ "post": post, "star": true, "title": "x" }),
        json!({ "delete": post, "text": "x" }),
        json!({ "delete": post, "edit": post }),
        json!({ "edit": post }),
        json!({ "edit": "zz", "text": "x" }),
    ] {
        let mut ask = odd.clone();
        ask["key"] = json!(key());
        let answer = post_json(&site, &setup, "prepare", &ask).await;
        assert!(has_status(&answer, 400), "{odd}: {answer}");
    }
    let ask = json!({ "key": key(), "delete": id_to_hex(&setup.topic) });
    let answer = post_json(&site, &setup, "prepare", &ask).await;
    assert!(has_status(&answer, 404), "{answer}");
    assert_eq!(answer_json(&answer)["code"], "missing");
}

#[tokio::test]
async fn the_post_page_links_star_comment_and_more_like_the_app() {
    let setup = setup();
    let site = writing_site(&setup);
    let post = id_to_hex(&setup.post);
    let comment = write(&site, &setup, json!({ "post": post, "text": "hi" }), None).await;
    let page = post_page(&site, &setup).await;
    let base = format!("/j/{}/write", id_to_hex(&setup.journal));
    let star = format!("href=\"{base}?star={post}\"");
    let reply = format!("href=\"{base}?post={post}\"");
    let more = format!("href=\"{base}?entry={post}\"");
    let at = |part: &str| page.find(part).unwrap_or_else(|| panic!("{part}: {page}"));
    assert!(
        at(&star) < at(&reply) && at(&reply) < at(&more),
        "app order"
    );
    assert!(page.contains(&format!("href=\"{base}?entry={comment}\"")));
    assert!(!page.contains("<script"), "reading pages keep no scripts");

    // A deleted comment has nothing left to do.
    write(&site, &setup, json!({ "delete": comment }), Some(&comment)).await;
    let page = post_page(&site, &setup).await;
    assert!(!page.contains(&format!("?entry={comment}")));

    // The server's tasks may still hold the first site, so use a new journal.
    let other = support::writer::setup();
    let reading = new_site(&other, |site| site.writing = Writing::Off);
    assert!(!post_page(&reading, &other).await.contains("/write?"));
}

async fn entry_page(site: &Arc<Site>, setup: &Setup, query: &str) -> String {
    let path = format!("GET /j/{}/write?{query}", id_to_hex(&setup.journal));
    ask(site, &path).await
}

#[tokio::test]
async fn the_entry_page_runs_our_script_and_has_the_edit_box() {
    let setup = setup();
    let site = new_site(&setup, |site| {
        site.ads.top = "<p>top ad</p>".into();
    });
    let post = id_to_hex(&setup.post);
    let page = entry_page(&site, &setup, &format!("entry={post}")).await;
    assert!(has_status(&page, 200), "{page}");
    assert!(page.contains("script-src 'self'"));
    assert!(!page.contains("<iframe"), "no ads where you write");
    assert!(page.to_lowercase().contains("x-robots-tag: noindex"));
    assert!(page.contains("data-kind=\"post\""));
    assert!(page.contains(&format!("data-author=\"{}\"", id_to_hex(&founder(&setup)))));
    assert!(page.contains("data-star=\"\"") && page.contains("data-editable=\"1\""));
    assert!(page.contains("id=\"edit-title\" maxlength=\"200\" required value=\"Hello\""));
    assert!(page.contains("required>\nwords</textarea>"), "{page}");
    let star = entry_page(&site, &setup, &format!("star={post}")).await;
    assert!(star.contains("data-star=\"on\""));
    let unstar = entry_page(&site, &setup, &format!("unstar={post}")).await;
    assert!(unstar.contains("data-star=\"off\""));
}

#[tokio::test]
async fn a_comment_has_no_title_and_no_star() {
    let setup = setup();
    let site = writing_site(&setup);
    let post = id_to_hex(&setup.post);
    let comment = write(
        &site,
        &setup,
        json!({ "post": post, "text": "a <b>comment</b>" }),
        None,
    )
    .await;
    let page = entry_page(&site, &setup, &format!("entry={comment}")).await;
    assert!(page.contains("data-kind=\"comment\""));
    assert!(!page.contains("edit-title"));
    assert!(
        page.contains("a &lt;b&gt;comment&lt;/b&gt;</textarea>"),
        "{page}"
    );
    assert!(
        page.contains(&format!("?at={comment}#c-{comment}")),
        "back to the comment"
    );
    for star in ["star", "unstar"] {
        let page = entry_page(&site, &setup, &format!("{star}={comment}")).await;
        assert!(has_status(&page, 404), "only posts have stars");
    }

    write(&site, &setup, json!({ "delete": comment }), Some(&comment)).await;
    let page = entry_page(&site, &setup, &format!("entry={comment}")).await;
    assert!(page.contains("data-deleted=\"1\"") && page.contains("data-editable=\"0\""));
    assert!(!page.contains("<textarea"));

    for odd in [
        format!("entry={}", id_to_hex(&setup.topic)),
        "entry=zz".to_string(),
    ] {
        let page = entry_page(&site, &setup, &odd).await;
        assert!(has_status(&page, 404), "{odd}");
    }
}

#[tokio::test]
async fn a_title_is_escaped_in_the_edit_box() {
    let setup = setup();
    let site = writing_site(&setup);
    let post = id_to_hex(&setup.post);
    let edit = json!({ "edit": post, "title": "\"><script>x</script>", "text": "w" });
    write(&site, &setup, edit, None).await;
    let page = entry_page(&site, &setup, &format!("entry={post}")).await;
    assert!(!page.contains("<script>x"), "{page}");
    assert!(
        page.contains("value=\"&quot;&gt;&lt;script&gt;x&lt;/script&gt;\""),
        "{page}"
    );
}

fn founder(setup: &Setup) -> journal_core::Id {
    journal_daemon::journals::me_in(&setup.home, &setup.journal)
        .unwrap()
        .id
}

#[tokio::test]
async fn right_after_a_star_the_post_shows_starred_and_unstar() {
    let setup = setup();
    let site = writing_site(&setup);
    let journal = id_to_hex(&setup.journal);
    let post = id_to_hex(&setup.post);
    let page = ask(&site, &format!("GET /j/{journal}/p/{post}?starred=1")).await;
    assert!(page.contains("★ Starred"), "{page}");
    assert!(page.contains(&format!("href=\"/j/{journal}/write?unstar={post}\"")));
    assert!(!page.contains("?star="));
    assert!(page.to_lowercase().contains("x-robots-tag: noindex"));

    let page = post_page(&site, &setup).await;
    assert!(page.contains("☆ Star") && !page.contains("★ Starred"));
    assert!(!page.contains("?unstar="));
}
