#![forbid(unsafe_code)]
// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop app: one window showing the page in `ui/`. The daemon runs
//! inside it; the page reaches it only through `commands`.

mod commands;
mod guard;
mod notify;
mod people;
mod state;
mod writes;

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use journal_daemon::alerts::LOOK_EVERY;
use journal_daemon::hex::id_to_hex;

use crate::state::{AppState, find_home};

/// The page hears this, with the journal's ID, when it changed.
const CHANGED: &str = "journal-changed";

fn main() {
    let Some(home) = find_home() else {
        eprintln!("could not find your home folder; set JOURNAL_HOME");
        std::process::exit(1);
    };
    let result = tauri::Builder::default()
        .manage(AppState::new(home))
        .invoke_handler(tauri::generate_handler![
            commands::journals,
            commands::open_journal,
            commands::topics,
            commands::posts,
            commands::post,
            commands::comments,
            commands::comment,
            commands::reveal,
            commands::sort,
            commands::set_sort,
            commands::set_drawer,
            commands::mark_read,
            commands::you,
            commands::starred,
            writes::new_post,
            writes::add_comment,
            writes::edit,
            writes::delete,
            writes::star,
            writes::hide,
            writes::unhide,
            writes::pin,
            writes::lock,
            people::petnames,
            people::set_petname,
            people::remove_petname,
            people::person,
            people::posts_by,
            people::profiles,
            notify::notices,
            notify::mark_notices_seen,
            notify::set_watch,
            notify::set_notify_level,
        ])
        .setup(|app| {
            open_window(app)?;
            send_alerts(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("the app stopped: {error}");
        std::process::exit(1);
    }
}

/// The one window. It may never leave the app's own pages (SPEC §8).
fn open_window(app: &mut tauri::App) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Journal")
        .inner_size(1000.0, 760.0)
        .min_inner_size(480.0, 400.0)
        .on_navigation(guard::stays_in_app)
        .disable_drag_drop_handler()
        .build()?;
    Ok(())
}

/// Pass each "journal changed" alert on to the page.
fn send_alerts(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let alerts = app.state::<AppState>().alerts.clone();
        let mut changed = alerts.start(LOOK_EVERY);
        while let Some(id) = changed.recv().await {
            // If the page is gone, there is no one to tell.
            let _ = app.emit(CHANGED, id_to_hex(&id));
        }
    });
}
