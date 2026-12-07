// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The pages, asked for over real HTTP.

mod support;

use journal_core::{Id, Seed};
use journal_daemon::hex::{digest_hex, id_to_hex};
use journal_daemon::server::Server;
use journal_daemon::{Home, Network, journals};
use journal_web::keyless::must_hold_no_keys;
use journal_web::look::Look;
use journal_web::shown::pick;
use support::{ask, home, new_journal, shown, site, site_with};

#[tokio::test]
async fn the_front_page_lists_journals_as_plain_text() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let name = "RC <script>Club";
    let open = new_journal(&home, name, "Drones & \"planes\"");
    let site = site("", vec![shown(&home, name, open)]);
    let answer = ask(&site, "GET /").await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("RC &lt;script&gt;Club"), "{answer}");
    assert!(answer.contains("Drones &amp; &quot;planes&quot;"));
    assert!(answer.contains("My &lt;Site&gt;"));
    assert!(!answer.contains("<script"));
}

#[tokio::test]
async fn an_empty_site_says_so() {
    let answer = ask(&site("", Vec::new()), "GET /").await;
    assert!(answer.contains("There are no journals here yet."));
}

#[tokio::test]
async fn every_answer_carries_the_safety_headers() {
    for (request, status) in [
        ("GET /forum/", "200"),
        ("GET /forum/style.css", "200"),
        ("GET /forum", "308"),
        ("GET /nope", "404"),
        ("POST /forum/", "405"),
    ] {
        let answer = ask(&site("/forum", Vec::new()), request).await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{request}: {answer}"
        );
        assert!(
            answer.contains("content-security-policy: default-src 'none'; style-src 'self';"),
            "{request}: {answer}"
        );
        assert!(answer.contains("frame-ancestors 'none'"), "{request}");
        assert!(answer.contains("x-content-type-options: nosniff"));
        assert!(answer.contains("referrer-policy: no-referrer"));
        assert!(answer.contains("cache-control: no-store"), "{request}");
        assert!(answer.contains("connection: close"), "{request}");
    }
}

#[tokio::test]
async fn a_path_goes_in_every_link() {
    let answer = ask(&site("/forum", Vec::new()), "GET /forum/").await;
    assert!(answer.contains("href=\"/forum/style.css\""));
    assert!(answer.contains("href=\"/forum/\""));
    let moved = ask(&site("/forum", Vec::new()), "GET /forum").await;
    assert!(moved.contains("location: /forum/"));
    let root = ask(&site("", Vec::new()), "GET /").await;
    assert!(root.contains("href=\"/style.css\""));
}

#[tokio::test]
async fn the_operators_look_is_on_every_page_within_the_csp() {
    let look = Look {
        css: "body { color: red }".to_string(),
        header: "<p>Our club</p>".to_string(),
        footer: "<p>Call <a href=\"https://x.example\">us</a></p>".to_string(),
    };
    let site = site_with("/f", Vec::new(), look);
    for request in ["GET /f/", "GET /nope"] {
        let answer = ask(&site, request).await;
        let own = answer.find("href=\"/f/site.css\"").unwrap();
        assert!(answer.find("href=\"/f/style.css\"").unwrap() < own);
        let header = answer.find("<p>Our club</p>").unwrap();
        let main = answer.find("<main>").unwrap();
        let footer = answer.find("<p>Call <a").unwrap();
        assert!(own < header && header < main && main < footer);
        assert!(answer.contains("default-src 'none'; style-src 'self'"));
    }
    let css = ask(&site, "GET /f/site.css").await;
    assert!(css.contains("body { color: red }") && css.contains("content-type: text/css"));
}

#[tokio::test]
async fn no_look_means_no_extra_style_sheet() {
    let site = site("", Vec::new());
    assert!(!ask(&site, "GET /").await.contains("site.css"));
    assert!(
        ask(&site, "GET /site.css")
            .await
            .starts_with("HTTP/1.1 404")
    );
}

/// Three journals, the last one private; only the first and last listed.
#[tokio::test]
async fn only_listed_public_journals_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let seed = Seed::from_bytes([7; 32]);
    let open = new_journal(&home, "Club", "Small drones.");
    let listed = open.store.id();
    drop(open);
    drop(journals::create(&home, &seed, "Unlisted", false).unwrap());
    let open = journals::create(&home, &seed, "Secret", true).unwrap();
    let private = open.store.id();
    drop(open);

    let server = Server::start(&home, Network::Lan { port: 0 })
        .await
        .unwrap();
    assert_eq!(server.served().len(), 3, "{:?}", server.problems);
    assert!(pick(server.served(), &[]).shown.is_empty());

    let missing = Id::hash_of(b"missing");
    let picked = pick(server.served(), &[listed, listed, private, missing]);
    server.close(&home).await.unwrap();

    assert_eq!(picked.shown.len(), 1, "listed twice, shown once");
    assert_eq!(picked.shown[0].name, "Club");
    assert_eq!(picked.shown[0].description, "Small drones.");
    assert_eq!(
        picked.problems,
        [
            format!("{}: it is private", digest_hex(&private)),
            format!("{}: we don't have it yet", digest_hex(&missing)),
        ]
    );
}

#[test]
fn a_data_folder_with_keys_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().join("new"));
    assert!(must_hold_no_keys(&home).is_ok(), "not made yet");
    home.make_folders().unwrap();
    assert!(must_hold_no_keys(&home).is_ok(), "empty");

    std::fs::write(home.dir().join("seed"), "words").unwrap();
    assert!(must_hold_no_keys(&home).is_err(), "a plain seed");
    std::fs::remove_file(home.dir().join("seed")).unwrap();

    std::fs::write(home.dir().join("seed.sealed"), "sealed").unwrap();
    assert!(must_hold_no_keys(&home).is_err(), "a sealed seed");
    std::fs::remove_file(home.dir().join("seed.sealed")).unwrap();

    journals::create(&home, &Seed::from_bytes([7; 32]), "Club", false).unwrap();
    assert!(must_hold_no_keys(&home).is_err(), "a device key");
}

#[tokio::test]
async fn a_journal_not_reached_yet_says_so_until_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let open = new_journal(&home, "Late Club", "Here at last");
    let id = open.store.id();
    let site = site("", Vec::new());
    site.set_waiting(vec![id]);
    let front = ask(&site, "GET /").await;
    assert!(front.contains("Not reached yet"), "{front}");
    assert!(!front.contains("There are no journals here yet."));
    let page = ask(&site, &format!("GET /j/{}", id_to_hex(&id))).await;
    assert!(page.starts_with("HTTP/1.1 503"), "{page}");
    assert!(page.contains("Not reached yet"), "{page}");

    // Reached: shown like any other, and no longer waiting.
    site.show(shown(&home, "Late Club", open));
    let front = ask(&site, "GET /").await;
    assert!(front.contains("Late Club"), "{front}");
    assert!(!front.contains("Not reached yet"), "{front}");
    let page = ask(&site, &format!("GET /j/{}", id_to_hex(&id))).await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
}

#[tokio::test]
async fn a_journal_not_listed_is_still_not_found() {
    let site = site("", Vec::new());
    site.set_waiting(vec![Id::hash_of(b"listed")]);
    let other = id_to_hex(&Id::hash_of(b"not listed"));
    let page = ask(&site, &format!("GET /j/{other}")).await;
    assert!(page.starts_with("HTTP/1.1 404"), "{page}");
}
