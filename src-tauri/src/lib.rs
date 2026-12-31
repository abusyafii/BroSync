mod commands;
mod logging;
mod watcher;

use std::sync::Arc;

use commands::AppState;
use tauri::Manager;
use tracing_subscriber::EnvFilter;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::from_default_env().add_directive("brosync=info".parse().unwrap()),
        )
        .try_init();

    logging::write_log("INFO", "BroSync desktop application starting");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .setup(|app| {
            let state = app.state::<AppState>();
            watcher::spawn_hotplug_watcher(app.handle().clone(), Arc::clone(&state.is_busy));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_mounted_drives,
            commands::get_disk_space,
            commands::get_default_ignore_patterns,
            commands::get_logs_path,
            commands::scan_and_diff,
            commands::execute_sync,
            commands::cancel_operation,
            commands::list_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::list_history,
            commands::clear_history,
            commands::export_history_report,
            commands::list_archived_versions,
            commands::restore_archived_version,
            commands::list_catalog_drives,
            commands::index_drive_now,
            commands::search_catalog,
            commands::find_cross_drive_duplicates,
            commands::remove_catalog_drive,
            commands::decrypt_vault_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running BroSync desktop application");
}
