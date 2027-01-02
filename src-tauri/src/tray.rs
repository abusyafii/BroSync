use brosync_core::{default_profiles_path, list_mounted_drives, load_profiles, resolve_profile};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::AppHandle;

pub const TRAY_ID: &str = "brosync-tray";

pub fn build_tray_menu(app: &AppHandle, status_label: &str) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;

    let show_item = MenuItem::with_id(app, "show", "Show BroSync", true, None::<&str>)?;
    let status_item = MenuItem::with_id(app, "status", status_label, false, None::<&str>)?;
    menu.append(&show_item)?;
    menu.append(&status_item)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;

    // Connected Drives summary
    let drives = list_mounted_drives();
    let drives_hdr = MenuItem::with_id(
        app,
        "hdr-drives",
        &format!("Connected Devices ({})", drives.len()),
        false,
        None::<&str>,
    )?;
    menu.append(&drives_hdr)?;

    if drives.is_empty() {
        let none = MenuItem::with_id(app, "drv-none", "  No external devices", false, None::<&str>)?;
        menu.append(&none)?;
    } else {
        for (idx, d) in drives.iter().take(6).enumerate() {
            let label = format!("  {} ({})", d.name, d.fs_type.to_uppercase());
            let item = MenuItem::with_id(app, format!("drv-{idx}"), &label, false, None::<&str>)?;
            menu.append(&item)?;
        }
    }

    // Ready (Online) Saved Profiles — clickable to open & scan!
    if let Ok(profiles) = load_profiles(&default_profiles_path()) {
        let online: Vec<_> = profiles
            .iter()
            .map(|p| resolve_profile(p, &drives))
            .filter(|r| r.drive_online)
            .collect();

        menu.append(&PredefinedMenuItem::separator(app)?)?;
        let prof_hdr = MenuItem::with_id(
            app,
            "hdr-profiles",
            &format!("Ready Profiles ({})", online.len()),
            false,
            None::<&str>,
        )?;
        menu.append(&prof_hdr)?;

        if online.is_empty() {
            let none =
                MenuItem::with_id(app, "prof-none", "  No online profiles", false, None::<&str>)?;
            menu.append(&none)?;
        } else {
            for r in online.iter().take(6) {
                let label = format!("  Scan: {}", r.profile.name);
                let item = MenuItem::with_id(
                    app,
                    format!("profile:{}", r.profile.id),
                    &label,
                    true,
                    None::<&str>,
                )?;
                menu.append(&item)?;
            }
        }
    }

    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit BroSync", true, None::<&str>)?;
    menu.append(&quit_item)?;

    Ok(menu)
}

pub fn refresh_tray_menu(app: &AppHandle, status_label: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = build_tray_menu(app, status_label) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(&format!("BroSync — {status_label}")));
    }
}

pub fn update_tray_tooltip(app: &AppHandle, tooltip: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(tooltip));
    }
}
