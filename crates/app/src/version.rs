//! The release number, shown in the Advanced drawer.

use tauri::AppHandle;

/// Tauri reads it from Cargo.toml, as tauri.conf.json has none.
#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}
