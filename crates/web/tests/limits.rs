// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Caps on visitors, over real connections.

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use journal_daemon::hex::id_to_hex;
use journal_web::capped::Capped;
use journal_web::limits::Limits;
use journal_web::pages::{MAX_READS, Site, serve};
use support::{ask, has_status, home, new_journal, shown, site};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

const ASK: &[u8] = b"GET / HTTP/1.1\r\nHost: test\r\n\r\n";
const SOON: Duration = Duration::from_millis(300);
const LONG: Duration = Duration::from_secs(10);

async fn start(limits: Limits) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, site("", Vec::new()), limits));
    address
}

/// Everything that comes until the connection ends, or "" if it is cut off.
async fn rest(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let _ = stream.read_to_end(&mut bytes).await;
    String::from_utf8_lossy(&bytes).to_string()
}

async fn get(address: SocketAddr) -> String {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(ASK).await.unwrap();
    rest(&mut stream).await
}

#[tokio::test]
async fn one_request_per_connection() {
    let address = start(Limits::default()).await;
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(&[ASK, ASK].concat()).await.unwrap();
    let all = timeout(LONG, rest(&mut stream)).await.unwrap();
    assert_eq!(all.matches("HTTP/1.1 200").count(), 1, "{all}");
    assert!(all.contains("connection: close"));
}

#[tokio::test]
async fn visitors_who_never_finish_asking_are_cut_off() {
    let address = start(Limits {
        to_ask: SOON,
        ..Limits::default()
    })
    .await;
    let began = Instant::now();
    let mut quiet = TcpStream::connect(address).await.unwrap();
    let mut slow = TcpStream::connect(address).await.unwrap();
    slow.write_all(b"GET / HTTP/1.1\r\nHost: t").await.unwrap();
    for stream in [&mut quiet, &mut slow] {
        let got = timeout(LONG, rest(stream)).await.expect("cut off");
        assert!(!got.contains("200 OK"), "{got}");
    }
    assert!(began.elapsed() >= SOON);

    // A byte now and then buys no more time.
    let began = Instant::now();
    let mut drip = TcpStream::connect(address).await.unwrap();
    while drip.write_all(b"x").await.is_ok() && began.elapsed() < LONG {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(began.elapsed() < LONG);
    assert!(get(address).await.contains("200 OK"), "others still get in");
}

#[tokio::test]
async fn visitors_who_never_read_are_cut_off() {
    let (ours, theirs) = tokio::io::duplex(64);
    let mut capped = Capped::new(ours, (), LONG, SOON, 1000);
    let write = capped.write_all(&[0; 10_000]);
    let error = timeout(LONG, write).await.expect("cut off").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    drop(theirs);
}

/// The time to ask is over, but the answer has begun: they may read on.
#[tokio::test]
async fn slow_readers_get_longer() {
    let (ours, mut theirs) = tokio::io::duplex(64);
    let mut capped = Capped::new(ours, (), SOON, LONG, 1000);
    let writing = tokio::spawn(async move {
        capped.write_all(&[7; 500]).await.unwrap();
    });
    tokio::time::sleep(SOON * 2).await;
    let mut got = Vec::new();
    theirs.read_to_end(&mut got).await.unwrap();
    assert_eq!(got.len(), 500);
    writing.await.unwrap();
}

#[tokio::test]
async fn huge_requests_are_cut_off() {
    let address = start(Limits {
        request_bytes: 4096,
        ..Limits::default()
    })
    .await;
    let mut stream = TcpStream::connect(address).await.unwrap();
    let mut sent = 0;
    stream.write_all(b"GET / HTTP/1.1\r\nX: ").await.unwrap();
    while sent < 1_000_000 {
        match timeout(LONG, stream.write_all(&[b'x'; 1000])).await {
            Ok(Ok(())) => sent += 1000,
            _ => break,
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(sent < 100_000, "{sent}");
    assert!(get(address).await.contains("200 OK"), "a small one is fine");
}

#[tokio::test]
async fn only_so_many_at_once() {
    let address = start(Limits {
        total: 2,
        ..Limits::default()
    })
    .await;
    let first = TcpStream::connect(address).await.unwrap();
    let _second = TcpStream::connect(address).await.unwrap();
    assert!(timeout(SOON, get(address)).await.is_err(), "it waits");
    drop(first);
    let answer = timeout(LONG, get(address)).await.expect("room again");
    assert!(answer.contains("200 OK"));
}

#[tokio::test]
async fn one_address_gets_only_its_share() {
    let limits = Limits {
        each: 1,
        spare_this_computer: false,
        ..Limits::default()
    };
    let address = start(limits).await;
    let mut held = TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(SOON).await;
    let refused = timeout(LONG, get(address)).await.expect("refused at once");
    assert!(!refused.contains("200 OK"), "{refused}");
    held.write_all(ASK).await.unwrap();
    assert!(rest(&mut held).await.contains("200 OK"));
    tokio::time::sleep(SOON).await;
    assert!(get(address).await.contains("200 OK"), "its place is back");

    // A proxy on this computer speaks for many visitors.
    let address = start(Limits {
        each: 1,
        ..Limits::default()
    })
    .await;
    let _held = TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(SOON).await;
    assert!(get(address).await.contains("200 OK"));
}

#[tokio::test(flavor = "multi_thread")]
async fn visitors_who_hang_up_cannot_pile_up_reads() {
    let dir = tempfile::tempdir().unwrap();
    let home = home(dir.path());
    let open = new_journal(&home, "Club", "");
    let journal = shown(&home, "Club", open);
    let address = format!("/j/{}", id_to_hex(&journal.id));
    let local = journal.local.clone();
    let site: Arc<Site> = site("", vec![journal]);
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let held = std::thread::spawn(move || {
        let _held = local.lock().unwrap();
        let _ = wait.recv();
    });
    let request = format!("GET {address}");
    for _ in 0..MAX_READS + 10 {
        let hung_up = timeout(Duration::from_millis(30), ask(&site, &request)).await;
        assert!(hung_up.is_err());
    }
    let free = site.reads().available_permits();
    assert_eq!(free, 0, "each waiting read keeps its turn");
    done.send(()).unwrap();
    held.join().unwrap();
    let answer = timeout(LONG, ask(&site, &request)).await.unwrap();
    assert!(has_status(&answer, 200));
    for _ in 0..100 {
        if site.reads().available_permits() == MAX_READS {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("turns never came back");
}
