//! Tauri's build step. Only the commands listed here can be called from
//! the page, and only if a capability file allows them.

const COMMANDS: &[&str] = &[
    "journals",
    "open_journal",
    "topics",
    "posts",
    "post",
    "comments",
    "comment",
    "reveal",
    "sort",
    "set_sort",
    "set_drawer",
    "mark_read",
    "you",
    "starred",
    "new_post",
    "add_comment",
    "edit",
    "delete",
    "star",
    "hide",
    "unhide",
    "pin",
    "lock",
    "petnames",
    "set_petname",
    "remove_petname",
    "person",
    "posts_by",
    "profiles",
    "notices",
    "mark_notices_seen",
    "set_watch",
    "set_notify_level",
    "seed_state",
    "new_seed_words",
    "save_seed",
    "protect_seed",
    "seed_words",
    "create_journal",
    "reset_passphrase",
    "join_journal",
    "members",
    "fork_journal",
    "set_my_name",
    "search",
    "sync_state",
    "approve",
    "waiting",
    "devices",
    "renew_device",
    "change_passphrase",
    "journal_info",
    "make_invite",
    "create_topic",
    "update_topic",
    "move_topic",
    "grant_mod",
    "remove_mod",
    "step_down",
    "revoke_member",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build step failed: {error}");
        std::process::exit(1);
    }
}
