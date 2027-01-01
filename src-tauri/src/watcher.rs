use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use brosync_core::{
    default_profiles_path, list_mounted_drives, load_profiles, resolve_profile, scan_and_diff,
    CompareMethod, DriveInfo, HotplugProfileNotification, ScanRequest,
};
use tauri::{AppHandle, Emitter};

use crate::logging;

fn drive_signature(drives: &[DriveInfo]) -> HashSet<String> {
    drives
        .iter()
        .map(|d| format!("{}|{}", d.mount_point, d.uuid.as_deref().unwrap_or("")))
        .collect()
}

fn format_bytes_human(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < units.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 || val >= 100.0 {
        format!("{val:.0} {}", units[idx])
    } else {
        format!("{val:.1} {}", units[idx])
    }
}

fn send_linux_desktop_notification(title: &str, body: &str) {
    let icon_path = std::env::var("HOME")
        .map(|h| format!("{h}/.local/share/icons/hicolor/128x128/apps/brosync.png"))
        .unwrap_or_default();

    let mut cmd = Command::new("notify-send");
    cmd.arg("--app-name=BroSync");
    if !icon_path.is_empty() && Path::new(&icon_path).exists() {
        cmd.arg("--icon").arg(&icon_path);
    }
    cmd.arg(title).arg(body);
    let _ = cmd.spawn();
}

pub fn spawn_hotplug_watcher(app: AppHandle, is_busy: Arc<AtomicBool>) {
    thread::spawn(move || {
        let mut prev_drives = list_mounted_drives();
        let mut prev_sig = drive_signature(&prev_drives);
        let mut ticks: u64 = 0;
        let mut notified_schedule: HashSet<String> = HashSet::new();

        loop {
            thread::sleep(Duration::from_secs(2));
            ticks += 1;

            let current_drives = list_mounted_drives();
            let current_sig = drive_signature(&current_drives);

            // Periodic Auto-Sync schedule check (every ~60 seconds)
            if ticks % 30 == 0 && !is_busy.load(Ordering::Relaxed) {
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                if let Ok(profiles) = load_profiles(&default_profiles_path()) {
                    for profile in &profiles {
                        let Some(interval_hrs) = profile.auto_sync_interval_hours else {
                            continue;
                        };
                        if interval_hrs == 0 {
                            continue;
                        }
                        let resolved = resolve_profile(profile, &current_drives);
                        if !resolved.drive_online {
                            notified_schedule.remove(&profile.id);
                            continue;
                        }
                        let last = profile.last_synced_at.unwrap_or(0);
                        let due = now_secs.saturating_sub(last) >= (interval_hrs as i64) * 3600;
                        if !due {
                            notified_schedule.remove(&profile.id);
                        } else if notified_schedule.insert(profile.id.clone()) {
                            let drive_label = resolved
                                .matched_drive_name
                                .clone()
                                .unwrap_or_else(|| "Destination".to_string());
                            let payload = HotplugProfileNotification {
                                profile_id: profile.id.clone(),
                                profile_name: profile.name.clone(),
                                drive_name: drive_label.clone(),
                                resolved_dest_path: resolved.resolved_dest_path.clone(),
                                pending_files: 0,
                                pending_bytes: 0,
                            };
                            let _ = app.emit("brosync://profile-drive-connected", &payload);
                            send_linux_desktop_notification(
                                "BroSync Scheduled Backup Due",
                                &format!(
                                    "Profile '{}' is due for its {}-hour backup to '{}'.",
                                    profile.name, interval_hrs, drive_label
                                ),
                            );
                        }
                    }
                }
            }

            if current_sig == prev_sig {
                continue;
            }

            // Determine newly connected drives
            let prev_uuids: HashSet<String> = prev_drives
                .iter()
                .filter_map(|d| d.uuid.clone())
                .collect();

            let newly_connected: Vec<&DriveInfo> = current_drives
                .iter()
                .filter(|d| {
                    let sig = format!("{}|{}", d.mount_point, d.uuid.as_deref().unwrap_or(""));
                    if prev_sig.contains(&sig) {
                        return false;
                    }
                    match &d.uuid {
                        Some(u) => !prev_uuids.contains(u),
                        None => true,
                    }
                })
                .collect();

            let _ = app.emit("brosync://drives-changed", &current_drives);
            logging::write_log(
                "INFO",
                &format!(
                    "Mount change detected ({} active external/MTP devices)",
                    current_drives.len()
                ),
            );

            // Check saved profiles with auto_prompt_on_connect for newly connected drives
            if !newly_connected.is_empty() && !is_busy.load(Ordering::Relaxed) {
                if let Ok(profiles) = load_profiles(&default_profiles_path()) {
                    for drive in &newly_connected {
                        let Some(drive_uuid) = drive.uuid.as_deref() else {
                            continue;
                        };
                        for profile in &profiles {
                            if !profile.auto_prompt_on_connect {
                                continue;
                            }
                            if profile.target_drive_uuid.as_deref() != Some(drive_uuid) {
                                continue;
                            }

                            let resolved = resolve_profile(profile, &current_drives);
                            if !resolved.drive_online {
                                continue;
                            }

                            // Run lightweight metadata quick-scan if both dirs exist
                            let mut pending_files = 0usize;
                            let mut pending_bytes = 0u64;
                            if Path::new(&profile.source_path).is_dir()
                                && Path::new(&resolved.resolved_dest_path).is_dir()
                            {
                                let cancel = AtomicBool::new(false);
                                if let Ok(scan) = scan_and_diff(
                                    &ScanRequest {
                                        source: profile.source_path.clone(),
                                        destination: resolved.resolved_dest_path.clone(),
                                        mode: profile.sync_mode,
                                        compare_method: CompareMethod::FastMetadata,
                                        ignore_patterns: profile.ignore_patterns.clone(),
                                        detect_moves: false,
                                        encrypted_mode: false,
                                    },
                                    &cancel,
                                    |_| {},
                                ) {
                                    pending_files =
                                        scan.summary.new_count + scan.summary.modified_count;
                                    pending_bytes = scan.summary.transfer_bytes;
                                }
                            }

                            let payload = HotplugProfileNotification {
                                profile_id: profile.id.clone(),
                                profile_name: profile.name.clone(),
                                drive_name: drive.name.clone(),
                                resolved_dest_path: resolved.resolved_dest_path.clone(),
                                pending_files,
                                pending_bytes,
                            };

                            let _ = app.emit("brosync://profile-drive-connected", &payload);

                            let body = if pending_files > 0 {
                                format!(
                                    "Drive '{}' connected — {} files ({}) ready for profile '{}'.",
                                    drive.name,
                                    pending_files,
                                    format_bytes_human(pending_bytes),
                                    profile.name
                                )
                            } else {
                                format!(
                                    "Drive '{}' connected — profile '{}' is ready to review.",
                                    drive.name, profile.name
                                )
                            };
                            send_linux_desktop_notification("BroSync Backup Ready", &body);
                            logging::write_log("INFO", &body);
                        }
                    }
                }
            }

            prev_drives = current_drives;
            prev_sig = current_sig;
        }
    });
}
