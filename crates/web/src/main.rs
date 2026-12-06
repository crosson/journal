#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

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
use journal_web::shown::pick;
use tokio::net::TcpListener;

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
    let result = serve_pages(&settings, look, ads, &server).await;
    let closed = server.close(&home).await.map_err(|e| e.to_string());
    result.and(closed)
}

async fn serve_pages(
    settings: &Settings,
    look: Look,
    ads: Ads,
    server: &Server,
) -> Result<(), String> {
    let wanted: Vec<Id> = settings.journals.iter().map(|l| l.journal).collect();
    let mut picked = pick(server.served(), &wanted);
    for journal in &mut picked.shown {
        journal.sync_soon = server.node().sync_soon_handle(&journal.id);
        journal.announcer = server.node().announcer(&journal.id);
    }
    for problem in &picked.problems {
        eprintln!("not showing {problem}");
    }
    for journal in &picked.shown {
        println!("showing {}", journal.name);
    }
    let mut site = Site::new(&settings.name, &settings.path, picked.shown, look, ads);
    site.writing = settings.writing;
    site.public = settings.public.clone();
    site.node = Some(server.node().id());
    if settings.connections_each == 0 {
        // A proxy elsewhere speaks for everyone: count only the whole site.
        site.prepares.each = 0;
        site.hand_ins.each = 0;
    }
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
        ended = serve(listener, Arc::new(site), limits) => ended.map_err(|e| e.to_string()),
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
