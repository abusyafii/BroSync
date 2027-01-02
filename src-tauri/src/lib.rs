mod autostart;
mod commands;
mod inhibitor;
mod logging;
mod tray;
mod watcher;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use commands::AppState;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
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
            watcher::spawn_hotplug_watcher(
                app.handle().clone(),
                Arc::clone(&state.is_busy),
                Arc::clone(&state.prevent_sleep),
            );

            // System Tray with dynamic Connected Devices, Ready Profiles & Quit menu
            let tray_menu = tray::build_tray_menu(app.handle(), "Ready")?;

            let mut tray_builder = TrayIconBuilder::with_id(tray::TRAY_ID)
                .menu(&tray_menu)
                .tooltip("BroSync — Ready")
                .on_menu_event(|app_handle, event| {
                    let id = event.id.as_ref();
                    if id == "show" {
                        if let Some(win) = app_handle.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    } else if id == "quit" {
                        app_handle.exit(0);
                    } else if let Some(profile_id) = id.strip_prefix("profile:") {
                        if let Some(win) = app_handle.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                        let _ = app_handle.emit("brosync://tray-open-profile", profile_id);
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(win) = tray.app_handle().get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _ = tray_builder.build(app);

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.close_to_tray.load(Ordering::Relaxed) {
                    api.prevent_close();
                    let _ = window.hide();
                    logging::write_log("INFO", "Window hidden to system tray");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_mounted_drives,
            commands::get_disk_space,
            commands::safe_eject_drive,
            commands::get_default_ignore_patterns,
            commands::get_ignore_presets,
            commands::get_logs_path,
            commands::set_app_runtime_prefs,
            commands::get_autostart_enabled,
            commands::set_autostart_enabled,
            commands::scan_and_diff,
            commands::execute_sync,
            commands::pause_operation,
            commands::resume_operation,
            commands::cancel_operation,
            commands::reveal_in_file_manager,
            commands::preview_diff_file,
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
            commands::verify_drive_integrity,
            commands::export_scrub_report,
            commands::search_catalog,
            commands::find_cross_drive_duplicates,
            commands::remove_catalog_drive,
            commands::decrypt_vault_path,
            commands::is_keyring_available,
            commands::store_profile_passphrase,
            commands::get_profile_passphrase,
            commands::delete_profile_passphrase,
        ])
        .run(tauri::generate_context!())
        .expect("error while running BroSync desktop application");
}
