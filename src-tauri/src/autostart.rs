use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
fn autostart_desktop_path() -> PathBuf {
    let config_dir = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    config_dir.join("autostart").join("brosync.desktop")
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join("app.brosync.desktop.plist")
}

pub fn get_autostart_enabled() -> bool {
    #[cfg(target_os = "linux")]
    {
        autostart_desktop_path().is_file()
    }
    #[cfg(target_os = "macos")]
    {
        launch_agent_path().is_file()
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "BroSync",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    let exe_path = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "brosync".to_string());

    #[cfg(target_os = "linux")]
    {
        let desktop_path = autostart_desktop_path();
        if !enabled {
            if desktop_path.exists() {
                fs::remove_file(&desktop_path).map_err(|e| e.to_string())?;
            }
            return Ok(false);
        }
        if let Some(parent) = desktop_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let icon_path = std::env::var("HOME")
            .map(|h| format!("{h}/.local/share/icons/hicolor/128x128/apps/brosync.png"))
            .unwrap_or_else(|_| "brosync".to_string());
        let contents = format!(
            "[Desktop Entry]\nType=Application\nName=BroSync\nComment=Smart Backup & Diff Utility\nExec={exe_path}\nIcon={icon_path}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        fs::write(&desktop_path, contents).map_err(|e| e.to_string())?;
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    {
        let plist = launch_agent_path();
        if !enabled {
            if plist.exists() {
                fs::remove_file(&plist).map_err(|e| e.to_string())?;
            }
            return Ok(false);
        }
        if let Some(parent) = plist.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let contents = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>app.brosync.desktop</string>\n<key>ProgramArguments</key><array><string>{exe_path}</string></array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n"
        );
        fs::write(&plist, contents).map_err(|e| e.to_string())?;
        Ok(true)
    }

    #[cfg(target_os = "windows")]
    {
        if !enabled {
            let _ = std::process::Command::new("reg")
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "BroSync",
                    "/f",
                ])
                .output();
            return Ok(false);
        }
        let out = std::process::Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "BroSync",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{exe_path}\""),
                "/f",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(true)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (enabled, exe_path);
        Err("Autostart is not supported on this platform".to_string())
    }
}
