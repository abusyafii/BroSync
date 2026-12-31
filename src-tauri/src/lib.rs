mod commands;

use commands::AppState;
use tracing_subscriber::EnvFilter;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("brosync=info".parse().unwrap()))
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::list_mounted_drives,
            commands::get_disk_space,
            commands::get_default_ignore_patterns,
            commands::scan_and_diff,
            commands::execute_sync,
            commands::cancel_operation,
        ])
        .run(tauri::generate_context!())
        .expect("error while running BroSync desktop application");
}
