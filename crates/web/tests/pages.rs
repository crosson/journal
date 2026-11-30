// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The pages, asked for over real HTTP.

use std::sync::Arc;

use journal_core::Seed;
use journal_daemon::hex::digest_hex;
use journal_daemon::journals::create_with;
use journal_daemon::server::Server;
use journal_daemon::{Home, Network, journals};
use journal_web::pages::{Site, router};
use journal_web::shown::{Shown, pick};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn site(path: &str, journals: Vec<Shown>) -> Site {
    Site {
        name: "My <Site>".to_string(),
        path: path.to_string(),
        journals,
    }
}

fn shown(name: &str, description: &str) -> Shown {
    Shown {
        id: journal_core::Id::hash_of(b"test"),
        name: name.to_string(),
        description: description.to_string(),
    }
}

/// The whole answer, headers and all. `request` is like "GET /".
async fn ask(site: Site, request: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        axum::serve(listener, router(Arc::new(site))).await.unwrap();
    });
    let mut stream = TcpStream::connect(address).await.unwrap();
    let text = format!("{request} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n");
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    serving.abort();
    answer
}

#[tokio::test]
async fn the_front_page_lists_journals_as_plain_text() {
    let journals = vec![shown("RC <script>Club", "Drones & \"planes\"")];
    let answer = ask(site("", journals), "GET /").await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("RC &lt;script&gt;Club"), "{answer}");
    assert!(answer.contains("Drones &amp; &quot;planes&quot;"));
    assert!(answer.contains("My &lt;Site&gt;"));
    assert!(!answer.contains("<script"));
}

#[tokio::test]
async fn an_empty_site_says_so() {
    let answer = ask(site("", Vec::new()), "GET /").await;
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
        let answer = ask(site("/forum", Vec::new()), request).await;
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
    }
}

#[tokio::test]
async fn a_path_goes_in_every_link() {
    let answer = ask(site("/forum", Vec::new()), "GET /forum/").await;
    assert!(answer.contains("href=\"/forum/style.css\""));
    assert!(answer.contains("href=\"/forum/\""));
    let moved = ask(site("/forum", Vec::new()), "GET /forum").await;
    assert!(moved.contains("location: /forum/"));
    let root = ask(site("", Vec::new()), "GET /").await;
    assert!(root.contains("href=\"/style.css\""));
}

/// Three journals, the last one private; only the first and last listed.
#[tokio::test]
async fn only_listed_public_journals_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::at(dir.path().to_path_buf());
    home.make_folders().unwrap();
    let seed = Seed::from_bytes([7; 32]);
    let knobs = journal_core::journal::Knobs::defaults();
    let open = create_with(&home, &seed, "Club", "Small drones.", knobs, None).unwrap();
    let listed = digest_hex(&open.store.id());
    drop(open);
    drop(journals::create(&home, &seed, "Unlisted", false).unwrap());
    let open = journals::create(&home, &seed, "Secret", true).unwrap();
    let private = digest_hex(&open.store.id());
    drop(open);

    let server = Server::start(&home, Network::Lan { port: 0 })
        .await
        .unwrap();
    assert_eq!(server.served().len(), 3, "{:?}", server.problems);
    assert!(pick(server.served(), &[]).shown.is_empty());

    let starts = [
        listed[..8].to_string(),
        listed.clone(),
        private[..8].to_string(),
        "0000000000".to_string(),
    ];
    let picked = pick(server.served(), &starts);
    server.close(&home).await.unwrap();

    assert_eq!(picked.shown.len(), 1, "listed twice, shown once");
    assert_eq!(picked.shown[0].name, "Club");
    assert_eq!(picked.shown[0].description, "Small drones.");
    assert_eq!(
        picked.problems,
        [
            format!("{}: it is private", &private[..8]),
            "0000000000: there is no such journal here".to_string()
        ]
    );
}
