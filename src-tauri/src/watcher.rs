use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use brosync_core::{
    append_history, default_profiles_path, execute_sync, generate_history_id,
    get_profile_passphrase, list_mounted_drives, load_profiles, mark_profile_synced,
    resolve_profile, scan_and_diff, CompareMethod, DiffStatus, DriveInfo,
    HotplugProfileNotification, ScanRequest, ScheduleAction, SyncActionItem, SyncActionKind,
    SyncHistoryEntry, SyncMode, SyncRequest,
};
use tauri::{AppHandle, Emitter};

use crate::inhibitor::SleepInhibitor;
use crate::logging;
use crate::tray;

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

pub fn send_desktop_notification(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    {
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

    #[cfg(target_os = "macos")]
    {
        let safe_title = title.replace('"', "\\\"");
        let safe_body = body.replace('"', "\\\"");
        let script = format!("display notification \"{safe_body}\" with title \"{safe_title}\"");
        let _ = Command::new("osascript").args(["-e", &script]).spawn();
    }

    #[cfg(target_os = "windows")]
    {
        let safe_title = title.replace('\'', "''");
        let safe_body = body.replace('\'', "''");
        let ps = format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
             $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
             $nodes = $xml.GetElementsByTagName('text'); $nodes[0].AppendChild($xml.CreateTextNode('{safe_title}')) | Out-Null; \
             $nodes[1].AppendChild($xml.CreateTextNode('{safe_body}')) | Out-Null; \
             $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
             [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('BroSync').Show($toast);"
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
            .spawn();
    }
}

pub fn spawn_hotplug_watcher(
    app: AppHandle,
    is_busy: Arc<AtomicBool>,
    prevent_sleep: Arc<AtomicBool>,
) {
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
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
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
                            continue;
                        }

                        // Optional automatic background Safe Copy execution
                        if profile.schedule_action == ScheduleAction::AutoRunSafeCopy
                            && profile.sync_mode == SyncMode::SafeCopy
                            && Path::new(&profile.source_path).is_dir()
                            && Path::new(&resolved.resolved_dest_path).is_dir()
                        {
                            if is_busy
                                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                .is_ok()
                            {
                                let _inhibitor = SleepInhibitor::acquire(
                                    prevent_sleep.load(Ordering::Relaxed),
                                    "Scheduled background backup",
                                );
                                let cancel = AtomicBool::new(false);
                                let passphrase = if profile.use_keyring {
                                    get_profile_passphrase(&profile.id).ok().flatten()
                                } else {
                                    None
                                };
                                let encrypted_mode =
                                    passphrase.as_deref().is_some_and(|p| !p.is_empty());

                                if let Ok(scan) = scan_and_diff(
                                    &ScanRequest {
                                        source: profile.source_path.clone(),
                                        destination: resolved.resolved_dest_path.clone(),
                                        mode: SyncMode::SafeCopy,
                                        compare_method: profile.compare_method,
                                        ignore_patterns: profile.ignore_patterns.clone(),
                                        detect_moves: profile.detect_moves,
                                        encrypted_mode,
                                        respect_ignore_files: profile.respect_ignore_files,
                                        sync_empty_dirs: profile.sync_empty_dirs,
                                        symlink_policy: profile.symlink_policy,
                                    },
                                    &cancel,
                                    |_| {},
                                ) {
                                    let actions: Vec<SyncActionItem> = scan
                                        .entries
                                        .iter()
                                        .filter(|e| e.default_selected)
                                        .filter_map(|e| {
                                            let action = match e.status {
                                                DiffStatus::New => SyncActionKind::CopyNew,
                                                DiffStatus::Modified => {
                                                    SyncActionKind::OverwriteModified
                                                }
                                                DiffStatus::Moved => SyncActionKind::MoveRenamed,
                                                _ => return None,
                                            };
                                            Some(SyncActionItem {
                                                relative_path: e.relative_path.clone(),
                                                action,
                                                expected_src_size: e.src_size,
                                                expected_src_mtime: e.src_mtime,
                                                move_from_path: e.moved_from.clone(),
                                            })
                                        })
                                        .collect();

                                    if !actions.is_empty() || !scan.empty_dirs_to_create.is_empty() {
                                        let req = SyncRequest {
                                            scan_id: scan.scan_id,
                                            source: profile.source_path.clone(),
                                            destination: resolved.resolved_dest_path.clone(),
                                            mode: SyncMode::SafeCopy,
                                            use_trash: profile.use_trash,
                                            verify_after_copy: profile.verify_after_copy,
                                            archive_before_overwrite: profile
                                                .archive_before_overwrite,
                                            archive_retention: None,
                                            max_bytes_per_sec: profile.max_bytes_per_sec,
                                            parallel_workers: None,
                                            encrypt_passphrase: passphrase,
                                            profile_id: Some(profile.id.clone()),
                                            profile_name: Some(profile.name.clone()),
                                            compare_method: Some(profile.compare_method),
                                            sync_empty_dirs: profile.sync_empty_dirs,
                                            empty_dirs: scan.empty_dirs_to_create,
                                            symlink_policy: profile.symlink_policy,
                                            pre_sync_hook: profile.pre_sync_hook.clone(),
                                            post_sync_hook: profile.post_sync_hook.clone(),
                                            actions,
                                        };
                                        if let Ok(rep) = execute_sync(&req, &cancel, |_| {}) {
                                            let done_ts = SystemTime::now()
                                                .duration_since(UNIX_EPOCH)
                                                .map(|d| d.as_secs() as i64)
                                                .unwrap_or(now_secs);
                                            let _ = append_history(
                                                &brosync_core::default_history_path(),
                                                SyncHistoryEntry {
                                                    id: generate_history_id(),
                                                    timestamp: done_ts,
                                                    profile_id: Some(profile.id.clone()),
                                                    profile_name: Some(profile.name.clone()),
                                                    source: profile.source_path.clone(),
                                                    destination: resolved
                                                        .resolved_dest_path
                                                        .clone(),
                                                    mode: SyncMode::SafeCopy,
                                                    compare_method: profile.compare_method,
                                                    verify_after_copy: profile.verify_after_copy,
                                                    report: rep.clone(),
                                                },
                                            );
                                            if !rep.cancelled && rep.aborted_reason.is_none() {
                                                let _ = mark_profile_synced(
                                                    &default_profiles_path(),
                                                    &profile.id,
                                                    done_ts,
                                                );
                                                send_desktop_notification(
                                                    "BroSync Auto-Backup Complete",
                                                    &format!(
                                                        "Profile '{}': {} copied, {} updated ({}).",
                                                        profile.name,
                                                        rep.copied_count,
                                                        rep.updated_count,
                                                        format_bytes_human(rep.bytes_transferred)
                                                    ),
                                                );
                                                let _ = app.emit("brosync://auto-sync-finished", &profile.id);
                                            }
                                        }
                                    } else {
                                        let _ = mark_profile_synced(
                                            &default_profiles_path(),
                                            &profile.id,
                                            now_secs,
                                        );
                                    }
                                }
                                is_busy.store(false, Ordering::SeqCst);
                                continue;
                            }
                        }

                        if notified_schedule.insert(profile.id.clone()) {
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
                            send_desktop_notification(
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
            tray::refresh_tray_menu(&app, "Ready");
            logging::write_log(
                "INFO",
                &format!(
                    "Mount change detected ({} active external/MTP/network devices)",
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
                                        respect_ignore_files: profile.respect_ignore_files,
                                        sync_empty_dirs: false,
                                        symlink_policy: profile.symlink_policy,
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
                            send_desktop_notification("BroSync Backup Ready", &body);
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
