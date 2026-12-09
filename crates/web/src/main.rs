#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use journal_core::Id;
use journal_daemon::hex::digest_hex;
use journal_daemon::server::Server;
use journal_daemon::{Home, Network};
use journal_web::ads::Ads;
use journal_web::keyless::must_hold_no_keys;
use journal_web::limits::Limits;
use journal_web::look::Look;
use journal_web::pages::MAX_WRITE_BYTES;
use journal_web::pages::{Site, serve};
use journal_web::settings::{Settings, Writing};
use journal_web::shown::{Picked, pick};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("journal-web: {why}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let file = std::env::args_os().nth(1);
    if file.as_deref() == Some("--version".as_ref()) {
        println!("journal-web {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let settings = Settings::load(file.as_deref().map(Path::new), |name| {
        std::env::var(name).ok()
    })
    .map_err(|e| e.to_string())?;
    let look = Look::load(&settings.look).map_err(|e| e.to_string())?;
    let ads = Ads::load(&settings.look).map_err(|e| e.to_string())?;
    let home = Home::at(settings.data.clone());
    must_hold_no_keys(&home)?;
    let mut server = Server::start(&home, Network::Internet)
        .await
        .map_err(|e| e.to_string())?;
    for problem in &server.problems {
        eprintln!("not serving {problem}");
    }
    for link in &settings.journals {
        if let Err(error) = server.follow(&home, link, None).await {
            eprintln!("could not follow {}: {error}", digest_hex(&link.journal));
        }
    }
    let site = Arc::new(make_site(&settings, look, ads, &server));
    let server = Arc::new(Mutex::new(server));
    let retrying = tokio::spawn(keep_following(home.clone(), server.clone(), site.clone()));
    let result = serve_site(&settings, site).await;
    retrying.abort();
    let _ = retrying.await;
    let closed = match Arc::try_unwrap(server) {
        Ok(server) => server.into_inner().close(&home).await,
        Err(_) => Ok(()),
    };
    result.and(closed.map_err(|e| e.to_string()))
}

fn make_site(settings: &Settings, look: Look, ads: Ads, server: &Server) -> Site {
    let waiting = unreached(server);
    let wanted: Vec<Id> = settings
        .journals
        .iter()
        .map(|l| l.journal)
        .filter(|id| !waiting.contains(id))
        .collect();
    let picked = shown_from(server, &wanted);
    for problem in &picked.problems {
        eprintln!("not showing {problem}");
    }
    for id in &waiting {
        eprintln!("not reached yet: {}; trying again later", digest_hex(id));
    }
    let mut site = Site::new(&settings.name, &settings.path, picked.shown, look, ads);
    site.set_waiting(waiting);
    site.writing = settings.writing;
    site.public = settings.public.clone();
    site.node = Some(server.node().id());
    if settings.connections_each == 0 {
        // A proxy elsewhere speaks for everyone: count only the whole site.
        site.prepares.each = 0;
        site.hand_ins.each = 0;
    }
    site
}

/// These served journals, ready to show, with their handles to sync.
fn shown_from(server: &Server, ids: &[Id]) -> Picked {
    let mut picked = pick(server.served(), ids);
    for journal in &mut picked.shown {
        journal.sync_soon = server.node().sync_soon_handle(&journal.id);
        journal.announcer = server.node().announcer(&journal.id);
        println!("showing {}", journal.name);
    }
    picked
}

fn unreached(server: &Server) -> Vec<Id> {
    server.unreached().iter().map(|u| u.journal()).collect()
}

/// Keep trying listed journals no peer answered for yet, and show each
/// one once it is reached. Stops when none are left.
async fn keep_following(home: Home, server: Arc<Mutex<Server>>, site: Arc<Site>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        let mut server = server.lock().await;
        if server.unreached().is_empty() {
            return;
        }
        let reached = server.retry_follows(&home, Instant::now()).await;
        let picked = shown_from(&server, &reached);
        for problem in &picked.problems {
            eprintln!("not showing {problem}");
        }
        for journal in picked.shown {
            site.show(journal);
        }
        site.set_waiting(unreached(&server));
    }
}

async fn serve_site(settings: &Settings, site: Arc<Site>) -> Result<(), String> {
    let listener = TcpListener::bind((settings.address, settings.port))
        .await
        .map_err(|e| format!("could not listen on port {}: {e}", settings.port))?;
    println!(
        "open http://{}:{}{}/",
        settings.address, settings.port, settings.path
    );
    let mut limits = Limits {
        total: settings.connections,
        each: settings.connections_each,
        ..Limits::default()
    };
    if settings.writing != Writing::Off {
        limits.request_bytes = MAX_WRITE_BYTES + 4 * 1024;
    }
    tokio::select! {
        ended = serve(listener, site, limits) => ended.map_err(|e| e.to_string()),
        stopped = wait_for_stop() => stopped,
    }
}

/// Ctrl-C, or the stop signal hosts send.
async fn wait_for_stop() -> Result<(), String> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut stop = signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
        tokio::select! {
            pressed = tokio::signal::ctrl_c() => pressed.map_err(|e| e.to_string()),
            _ = stop.recv() => Ok(()),
        }
    }
    #[cfg(not(unix))]
    tokio::signal::ctrl_c().await.map_err(|e| e.to_string())
}
