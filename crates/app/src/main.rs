#![forbid(unsafe_code)]
// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop app: one window showing the page in `ui/`. The daemon runs
//! inside it; the page reaches it only through `commands`.

mod admins;
mod approvals;
mod blocking;
mod commands;
mod create;
mod devices;
mod forking;
mod guard;
mod images;
mod importing;
mod info;
mod join;
mod keeping;
mod limits;
mod links;
mod manage;
mod mentions;
mod muting;
mod notify;
mod people;
mod seed;
mod state;
mod status;
mod version;
mod volumes;
mod writes;

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use journal_daemon::Network;
use journal_daemon::alerts::LOOK_EVERY;
use journal_daemon::hex::{id_to_hex, to_hex};
use journal_daemon::server::Server;

use crate::state::{AppState, find_home};

/// The page hears this, with the journal's ID, when it changed.
const CHANGED: &str = "journal-changed";

fn main() {
    let Some(home) = find_home() else {
        eprintln!("could not find your home folder; set JOURNAL_HOME");
        std::process::exit(1);
    };
    let built = tauri::Builder::default()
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
            commands::search,
            writes::new_post,
            writes::add_comment,
            writes::edit,
            writes::delete,
            writes::star,
            writes::approve,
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
            seed::seed_state,
            seed::new_seed_words,
            seed::save_seed,
            seed::protect_seed,
            seed::seed_words,
            seed::reset_passphrase,
            seed::set_my_name,
            create::create_journal,
            join::join_journal,
            importing::import_fetch,
            importing::import_find,
            importing::import_finish,
            forking::members,
            forking::fork_journal,
            status::sync_state,
            approvals::waiting,
            devices::devices,
            devices::renew_device,
            devices::preview_pair,
            devices::pair_browser,
            devices::turn_off_device,
            devices::change_passphrase,
            info::journal_info,
            info::image_policy,
            info::make_invite,
            manage::create_topic,
            manage::update_topic,
            manage::move_topic,
            manage::grant_mod,
            manage::remove_mod,
            manage::step_down,
            manage::revoke_member,
            manage::change_settings,
            admins::admins,
            admins::propose_admin,
            admins::add_approval,
            admins::finish_proposal,
            admins::cancel_proposal,
            admins::read_proposal,
            admins::approve_proposal,
            admins::approve_vote,
            admins::cancel_vote,
            admins::vote_to_block,
            mentions::find_members,
            links::check_link,
            links::open_link,
            images::check_image,
            images::render_image,
            images::cancel_image,
            muting::mutes,
            muting::set_mute,
            blocking::blocked_nodes,
            blocking::block_node,
            blocking::unblock_node,
            blocking::automatic_blocks,
            limits::network_limits,
            limits::set_network_limits,
            version::app_version,
            muting::set_hidden,
            keeping::put_away_journal,
            keeping::put_away_journals,
            keeping::bring_back_journal,
            keeping::key_kept_for,
            keeping::delete_journal,
            volumes::start_volume,
            volumes::volumes,
            volumes::archive_journal,
            volumes::join_volume,
        ])
        .setup(|app| {
            open_window(app)?;
            send_alerts(app.handle().clone());
            start_sync(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|handle, event| {
            if let tauri::RunEvent::Exit = event {
                stop_sync(handle);
            }
        }),
        Err(error) => {
            eprintln!("the app stopped: {error}");
            std::process::exit(1);
        }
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

/// Start the sync node and serve every journal, without holding up the
/// window. `JOURNAL_LAN=1` keeps it to this network, for testing, on
/// `JOURNAL_PORT` if set.
fn start_sync(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        match Server::start(&state.home, network()).await {
            Ok(server) => {
                eprintln!("node {}", to_hex(&server.node().id()));
                for addr in server.node().addresses() {
                    eprintln!("address {addr}");
                }
                for problem in &server.problems {
                    eprintln!("not serving {problem}");
                }
                for served in server.served() {
                    eprintln!("opened {}: {}", served.name, served.laps);
                }
                state.set_server(Some(server));
            }
            Err(error) => {
                eprintln!("sync could not start: {error}");
                state.set_server(None);
            }
        }
    });
}

fn network() -> Network {
    if std::env::var_os("JOURNAL_LAN").is_none() {
        return Network::Internet;
    }
    let port = std::env::var("JOURNAL_PORT")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    Network::Lan { port }
}

/// Save who we met and close connections politely.
fn stop_sync(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    if let Some(server) = state.take_server() {
        let home = state.home.clone();
        if let Err(error) = tauri::async_runtime::block_on(server.close(&home)) {
            eprintln!("could not save peers: {error}");
        }
    }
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
