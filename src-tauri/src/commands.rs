use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use brosync_core::{
    append_history, built_in_ignore_presets, clear_history as core_clear_history,
    default_catalog_db_path, default_history_path, default_profiles_path,
    delete_profile as core_delete_profile, delete_profile_passphrase as core_delete_passphrase,
    execute_sync_controlled, export_history_entry_csv, export_history_entry_json,
    export_history_entry_txt, find_cross_drive_duplicates as core_find_dupes, generate_history_id,
    get_profile_passphrase as core_get_passphrase, index_drive_snapshot,
    is_keyring_available as core_is_keyring_available,
    list_archived_versions as core_list_archived_versions,
    list_catalog_drives as core_list_catalog_drives, load_history, load_profiles,
    mark_profile_synced, remove_catalog_drive as core_remove_catalog_drive, resolve_profile,
    restore_archived_version as core_restore_archived_version,
    safe_eject_drive as core_safe_eject_drive, search_catalog as core_search_catalog,
    split_path_into_drive_and_relative, store_profile_passphrase as core_store_passphrase,
    upsert_profile, verify_drive_integrity as core_verify_drive_integrity, ArchivedVersion,
    BackupProfile, CatalogDriveRecord, CatalogSearchHit, CompareMethod, CrossDriveDuplicateGroup,
    DiffPreviewLine, DiskSpace, DriveInfo, DriveScrubReport, EjectResult, FilePreviewResult,
    IgnoreMatcher, IgnorePreset, PauseController, ResolvedProfile, ScanPhase, ScanProgressEvent,
    ScanRequest, ScanResult, ScrubProgressEvent, SyncHistoryEntry, SyncProgressEvent, SyncReport,
    SyncRequest, DEFAULT_IGNORE_PATTERNS,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};

use crate::autostart;
use crate::inhibitor::SleepInhibitor;
use crate::logging;
use crate::tray;

pub struct AppState {
    pub cancel_flag: Arc<AtomicBool>,
    pub pause_ctrl: Arc<PauseController>,
    pub is_busy: Arc<AtomicBool>,
    pub close_to_tray: Arc<AtomicBool>,
    pub prevent_sleep: Arc<AtomicBool>,
    pub last_scan_id: Arc<Mutex<Option<String>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_ctrl: Arc::new(PauseController::new()),
            is_busy: Arc::new(AtomicBool::new(false)),
            close_to_tray: Arc::new(AtomicBool::new(false)),
            prevent_sleep: Arc::new(AtomicBool::new(true)),
            last_scan_id: Arc::new(Mutex::new(None)),
        }
    }
}

struct BusyGuard {
    flag: Arc<AtomicBool>,
}

impl BusyGuard {
    fn acquire(flag: &Arc<AtomicBool>) -> Result<Self, String> {
        if flag
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("Another scan or sync operation is already running".to_string());
        }
        Ok(Self {
            flag: Arc::clone(flag),
        })
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn list_mounted_drives() -> Result<Vec<DriveInfo>, String> {
    tauri::async_runtime::spawn_blocking(brosync_core::list_mounted_drives)
        .await
        .map_err(|e| format!("Failed to list mounted drives: {e}"))
}

#[tauri::command]
pub async fn get_disk_space(path: String) -> Result<DiskSpace, String> {
    tauri::async_runtime::spawn_blocking(move || {
        brosync_core::get_disk_space(Path::new(&path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Disk space task failed: {e}"))?
}

#[tauri::command]
pub async fn safe_eject_drive(mount_point: String) -> Result<EjectResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let res = core_safe_eject_drive(Path::new(&mount_point)).map_err(|e| e.to_string())?;
        logging::write_log("INFO", &format!("Safe eject '{mount_point}': {}", res.message));
        Ok(res)
    })
    .await
    .map_err(|e| format!("Safe eject task failed: {e}"))?
}

#[tauri::command]
pub fn get_default_ignore_patterns() -> Vec<String> {
    DEFAULT_IGNORE_PATTERNS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

#[tauri::command]
pub fn get_ignore_presets() -> Vec<IgnorePreset> {
    built_in_ignore_presets()
}

#[tauri::command]
pub fn get_logs_path() -> String {
    logging::log_file_path().to_string_lossy().into_owned()
}

#[tauri::command]
pub fn set_app_runtime_prefs(
    close_to_tray: bool,
    prevent_sleep: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.close_to_tray.store(close_to_tray, Ordering::Relaxed);
    state.prevent_sleep.store(prevent_sleep, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub fn get_autostart_enabled() -> bool {
    autostart::get_autostart_enabled()
}

#[tauri::command]
pub fn set_autostart_enabled(enabled: bool) -> Result<bool, String> {
    autostart::set_autostart_enabled(enabled)
}

#[tauri::command]
pub async fn scan_and_diff(
    request: ScanRequest,
    on_progress: Channel<ScanProgressEvent>,
    state: State<'_, AppState>,
) -> Result<ScanResult, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);
    let _inhibitor = SleepInhibitor::acquire(
        state.prevent_sleep.load(Ordering::Relaxed),
        "Scanning directories",
    );

    let cancel_flag = Arc::clone(&state.cancel_flag);
    let last_scan_id = Arc::clone(&state.last_scan_id);

    logging::write_log(
        "INFO",
        &format!(
            "Scan started: '{}' -> '{}' (mode={:?}, compare={:?}, detect_moves={})",
            request.source,
            request.destination,
            request.mode,
            request.compare_method,
            request.detect_moves
        ),
    );

    let result = tauri::async_runtime::spawn_blocking(move || {
        brosync_core::scan_and_diff(&request, &cancel_flag, |evt| {
            let _ = on_progress.send(evt);
        })
    })
    .await
    .map_err(|e| format!("Scan task failed: {e}"))?
    .map_err(|e| {
        logging::write_log("ERROR", &format!("Scan failed: {e}"));
        e.to_string()
    })?;

    if let Ok(mut guard) = last_scan_id.lock() {
        *guard = Some(result.scan_id.clone());
    }

    logging::write_log(
        "INFO",
        &format!(
            "Scan finished in {}ms: new={}, mod={}, moved={}, identical={}, destOnly={}, warnings={}",
            result.summary.scan_duration_ms,
            result.summary.new_count,
            result.summary.modified_count,
            result.summary.moved_count,
            result.summary.identical_count,
            result.summary.dest_only_count,
            result.warnings.len()
        ),
    );

    Ok(result)
}

fn auto_index_destination_drive(dest_path: &str, verified_hashes: HashMap<String, String>) {
    let drives = brosync_core::list_mounted_drives();
    let Some((drive, rel_subpath)) = split_path_into_drive_and_relative(dest_path, &drives) else {
        return;
    };
    if drive.uuid.is_none() {
        return;
    }
    let Ok(ignore) = IgnoreMatcher::from_patterns(&[], true) else {
        return;
    };
    let cancel = AtomicBool::new(false);
    if let Ok(scan) = brosync_core::scanner::scan_directory(
        Path::new(dest_path),
        &ignore,
        ScanPhase::ScanningDestination,
        &cancel,
        &mut |_| {},
    ) {
        let mut files: Vec<_> = scan.files.into_values().collect();
        if !verified_hashes.is_empty() {
            for f in &mut files {
                if let Some(h) = verified_hashes.get(&f.relative_path) {
                    f.blake3_hash = Some(h.clone());
                }
            }
        }
        if let Ok(indexed) =
            index_drive_snapshot(&default_catalog_db_path(), &drive, &rel_subpath, &files)
        {
            logging::write_log(
                "INFO",
                &format!(
                    "Offline catalog indexed {} files for drive '{}' (subpath='{}', verified_hashes={})",
                    indexed,
                    drive.name,
                    rel_subpath,
                    verified_hashes.len()
                ),
            );
        }
    }
}

#[tauri::command]
pub async fn execute_sync(
    app: AppHandle,
    request: SyncRequest,
    on_progress: Channel<SyncProgressEvent>,
    state: State<'_, AppState>,
) -> Result<SyncReport, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);
    state.pause_ctrl.resume();
    let _inhibitor = SleepInhibitor::acquire(
        state.prevent_sleep.load(Ordering::Relaxed),
        "Backup transfer in progress",
    );

    let cancel_flag = Arc::clone(&state.cancel_flag);
    let pause_ctrl = Arc::clone(&state.pause_ctrl);
    let req_clone = request.clone();
    let app_for_progress = app.clone();

    tray::refresh_tray_menu(&app, "Backup in progress...");

    logging::write_log(
        "INFO",
        &format!(
            "Sync started: '{}' -> '{}' ({} actions, mode={:?}, verify={}, archive={})",
            request.source,
            request.destination,
            request.actions.len(),
            request.mode,
            request.verify_after_copy,
            request.archive_before_overwrite
        ),
    );

    let report = tauri::async_runtime::spawn_blocking(move || {
        execute_sync_controlled(&request, &cancel_flag, Some(&pause_ctrl), |evt| {
            let pct = if evt.total_bytes > 0 {
                ((evt.bytes_transferred * 100) / evt.total_bytes).min(100)
            } else {
                0
            };
            tray::update_tray_tooltip(
                &app_for_progress,
                &format!(
                    "BroSync — {:?} {}% ({}/{})",
                    evt.stage, pct, evt.completed_files, evt.total_files
                ),
            );
            let _ = on_progress.send(evt);
        })
    })
    .await
    .map_err(|e| {
        tray::refresh_tray_menu(&app, "Ready");
        format!("Sync task failed: {e}")
    })?
    .map_err(|e| {
        tray::refresh_tray_menu(&app, "Ready");
        logging::write_log("ERROR", &format!("Sync failed: {e}"));
        e.to_string()
    })?;

    tray::refresh_tray_menu(&app, "Ready");

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let history_entry = SyncHistoryEntry {
        id: generate_history_id(),
        timestamp: now_secs,
        profile_id: req_clone.profile_id.clone(),
        profile_name: req_clone.profile_name.clone(),
        source: req_clone.source.clone(),
        destination: req_clone.destination.clone(),
        mode: req_clone.mode,
        compare_method: req_clone.compare_method.unwrap_or(CompareMethod::FastMetadata),
        verify_after_copy: req_clone.verify_after_copy,
        report: report.clone(),
    };
    let _ = append_history(&default_history_path(), history_entry);

    if !report.cancelled && report.aborted_reason.is_none() {
        if let Some(pid) = req_clone.profile_id.as_deref() {
            let _ = mark_profile_synced(&default_profiles_path(), pid, now_secs);
        }
        let verified_hashes: HashMap<String, String> = report
            .action_logs
            .iter()
            .filter_map(|log| {
                log.verified_hash
                    .as_ref()
                    .map(|h| (log.relative_path.clone(), h.clone()))
            })
            .collect();
        let dest_for_catalog = req_clone.destination.clone();
        std::thread::spawn(move || {
            auto_index_destination_drive(&dest_for_catalog, verified_hashes);
        });
    }

    logging::write_log(
        "INFO",
        &format!(
            "Sync finished in {}ms: copied={}, updated={}, moved={}, archived={}, resumed={}, verified={}, deleted={}, failed={}, cancelled={}",
            report.duration_ms,
            report.copied_count,
            report.updated_count,
            report.moved_count,
            report.archived_count,
            report.resumed_count,
            report.verified_count,
            report.deleted_count,
            report.failed_items.len(),
            report.cancelled
        ),
    );

    Ok(report)
}

#[tauri::command]
pub fn pause_operation(state: State<'_, AppState>) -> Result<(), String> {
    state.pause_ctrl.pause();
    logging::write_log("INFO", "Sync paused by user");
    Ok(())
}

#[tauri::command]
pub fn resume_operation(state: State<'_, AppState>) -> Result<(), String> {
    state.pause_ctrl.resume();
    logging::write_log("INFO", "Sync resumed by user");
    Ok(())
}

#[tauri::command]
pub fn cancel_operation(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_flag.store(true, Ordering::SeqCst);
    state.pause_ctrl.resume();
    logging::write_log("WARN", "Cancellation requested by user");
    Ok(())
}

// ============================================================
// File Manager Reveal & Quick Diff / Image Preview
// ============================================================

#[tauri::command]
pub fn reveal_in_file_manager(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    let open_target = if target.is_dir() {
        target.to_path_buf()
    } else if let Some(parent) = target.parent() {
        if parent.exists() {
            parent.to_path_buf()
        } else {
            return Err(format!("Path does not exist: {path}"));
        }
    } else {
        return Err(format!("Path does not exist: {path}"));
    };

    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(&open_target)
            .spawn()
            .map_err(|e| format!("Failed to open file manager: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&open_target)
            .spawn()
            .map_err(|e| format!("Failed to open Finder: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&open_target)
            .spawn()
            .map_err(|e| format!("Failed to open Explorer: {e}"))?;
    }
    Ok(())
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn image_mime_for_ext(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn compute_simple_line_diff(old_text: &str, new_text: &str, max_lines: usize) -> Vec<DiffPreviewLine> {
    let old_lines: Vec<&str> = old_text.lines().take(max_lines).collect();
    let new_lines: Vec<&str> = new_text.lines().take(max_lines).collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut j = 0usize;

    while i < old_lines.len() || j < new_lines.len() {
        if i < old_lines.len() && j < new_lines.len() && old_lines[i] == new_lines[j] {
            out.push(DiffPreviewLine {
                kind: "same".to_string(),
                text: old_lines[i].to_string(),
            });
            i += 1;
            j += 1;
            continue;
        }
        // Small lookahead window (8 lines) to resync after insertions/deletions
        let mut found_in_new = None;
        if i < old_lines.len() {
            for k in (j + 1)..(j + 8).min(new_lines.len()) {
                if old_lines[i] == new_lines[k] {
                    found_in_new = Some(k);
                    break;
                }
            }
        }
        let mut found_in_old = None;
        if j < new_lines.len() {
            for k in (i + 1)..(i + 8).min(old_lines.len()) {
                if new_lines[j] == old_lines[k] {
                    found_in_old = Some(k);
                    break;
                }
            }
        }

        if let Some(k) = found_in_new {
            while j < k {
                out.push(DiffPreviewLine {
                    kind: "added".to_string(),
                    text: new_lines[j].to_string(),
                });
                j += 1;
            }
        } else if let Some(k) = found_in_old {
            while i < k {
                out.push(DiffPreviewLine {
                    kind: "removed".to_string(),
                    text: old_lines[i].to_string(),
                });
                i += 1;
            }
        } else {
            if i < old_lines.len() {
                out.push(DiffPreviewLine {
                    kind: "removed".to_string(),
                    text: old_lines[i].to_string(),
                });
                i += 1;
            }
            if j < new_lines.len() {
                out.push(DiffPreviewLine {
                    kind: "added".to_string(),
                    text: new_lines[j].to_string(),
                });
                j += 1;
            }
        }
    }
    out
}

#[tauri::command]
pub async fn preview_diff_file(
    source_root: String,
    dest_root: String,
    relative_path: String,
) -> Result<FilePreviewResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let src_path = Path::new(&source_root).join(&relative_path);
        let dst_path = Path::new(&dest_root).join(&relative_path);

        let meta_of = |p: &Path| -> (Option<u64>, Option<i64>) {
            match fs::metadata(p) {
                Ok(m) => {
                    let mt = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64);
                    (Some(m.len()), mt)
                }
                Err(_) => (None, None),
            }
        };

        let (src_size, src_mtime) = meta_of(&src_path);
        let (dst_size, dst_mtime) = meta_of(&dst_path);

        // Image preview (up to 4 MiB each)
        if let Some(mime) = image_mime_for_ext(Path::new(&relative_path)) {
            let max_img = 4 * 1024 * 1024;
            let load_img = |p: &Path, sz: Option<u64>| -> Option<String> {
                if sz.unwrap_or(u64::MAX) > max_img {
                    return None;
                }
                let bytes = fs::read(p).ok()?;
                Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
            };
            let src_img = load_img(&src_path, src_size);
            let dst_img = load_img(&dst_path, dst_size);
            let note = if src_img.is_none() && dst_img.is_none() {
                Some("Image exceeds 4 MiB preview limit.".to_string())
            } else {
                None
            };
            return Ok(FilePreviewResult {
                kind: "image".to_string(),
                src_size,
                dst_size,
                src_mtime,
                dst_mtime,
                diff_lines: Vec::new(),
                src_image_data_url: src_img,
                dst_image_data_url: dst_img,
                note,
            });
        }

        // UTF-8 text diff preview (up to 512 KiB each)
        let max_txt = 512 * 1024;
        if src_size.unwrap_or(0) <= max_txt && dst_size.unwrap_or(0) <= max_txt {
            let src_bytes = fs::read(&src_path).ok();
            let dst_bytes = fs::read(&dst_path).ok();
            let is_text = |b: &Option<Vec<u8>>| -> bool {
                match b {
                    None => true,
                    Some(v) => !v.contains(&0) && std::str::from_utf8(v).is_ok(),
                }
            };
            if (src_bytes.is_some() || dst_bytes.is_some())
                && is_text(&src_bytes)
                && is_text(&dst_bytes)
            {
                let old_s = dst_bytes
                    .as_deref()
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .unwrap_or("");
                let new_s = src_bytes
                    .as_deref()
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .unwrap_or("");
                let diff_lines = compute_simple_line_diff(old_s, new_s, 350);
                let truncated = old_s.lines().count() > 350 || new_s.lines().count() > 350;
                return Ok(FilePreviewResult {
                    kind: "text".to_string(),
                    src_size,
                    dst_size,
                    src_mtime,
                    dst_mtime,
                    diff_lines,
                    src_image_data_url: None,
                    dst_image_data_url: None,
                    note: if truncated {
                        Some("Preview truncated at 350 lines.".to_string())
                    } else {
                        None
                    },
                });
            }
        }

        Ok(FilePreviewResult {
            kind: "binary".to_string(),
            src_size,
            dst_size,
            src_mtime,
            dst_mtime,
            diff_lines: Vec::new(),
            src_image_data_url: None,
            dst_image_data_url: None,
            note: Some("Binary or large file (> 512 KiB) — showing metadata comparison only.".to_string()),
        })
    })
    .await
    .map_err(|e| format!("Preview task failed: {e}"))?
}

// ============================================================
// Phase 2: Saved Backup Profiles & History Commands
// ============================================================

#[tauri::command]
pub async fn list_profiles() -> Result<Vec<ResolvedProfile>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let profiles = load_profiles(&default_profiles_path()).map_err(|e| e.to_string())?;
        let drives = brosync_core::list_mounted_drives();
        Ok(profiles
            .iter()
            .map(|p| resolve_profile(p, &drives))
            .collect())
    })
    .await
    .map_err(|e| format!("Failed to list profiles: {e}"))?
}

#[tauri::command]
pub async fn save_profile(
    app: AppHandle,
    mut profile: BackupProfile,
) -> Result<ResolvedProfile, String> {
    let resolved = tauri::async_runtime::spawn_blocking(move || {
        let drives = brosync_core::list_mounted_drives();

        if let Some((drive, rel)) =
            split_path_into_drive_and_relative(&profile.fallback_dest_path, &drives)
        {
            profile.target_drive_uuid = drive.uuid.clone();
            profile.target_drive_label = Some(drive.name.clone());
            profile.target_relative_dir = rel;
        }

        let saved = upsert_profile(&default_profiles_path(), profile).map_err(|e| e.to_string())?;
        logging::write_log("INFO", &format!("Saved backup profile '{}'", saved.name));
        Ok::<_, String>(resolve_profile(&saved, &drives))
    })
    .await
    .map_err(|e| format!("Failed to save profile: {e}"))??;
    tray::refresh_tray_menu(&app, "Ready");
    Ok(resolved)
}

#[tauri::command]
pub async fn delete_profile(app: AppHandle, id: String) -> Result<bool, String> {
    let removed = tauri::async_runtime::spawn_blocking(move || {
        let _ = core_delete_passphrase(&id);
        let removed =
            core_delete_profile(&default_profiles_path(), &id).map_err(|e| e.to_string())?;
        if removed {
            logging::write_log("INFO", &format!("Deleted backup profile '{id}'"));
        }
        Ok::<_, String>(removed)
    })
    .await
    .map_err(|e| format!("Failed to delete profile: {e}"))??;
    tray::refresh_tray_menu(&app, "Ready");
    Ok(removed)
}

#[tauri::command]
pub async fn list_history() -> Result<Vec<SyncHistoryEntry>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        load_history(&default_history_path()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to list history: {e}"))?
}

#[tauri::command]
pub async fn clear_history() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        core_clear_history(&default_history_path()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to clear history: {e}"))?
}

#[tauri::command]
pub async fn export_history_report(
    entry_id: String,
    format: String,
    target_path: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let entries = load_history(&default_history_path()).map_err(|e| e.to_string())?;
        let entry = entries
            .iter()
            .find(|e| e.id == entry_id)
            .ok_or_else(|| format!("History entry '{entry_id}' not found"))?;

        let content = match format.to_lowercase().as_str() {
            "json" => export_history_entry_json(entry).map_err(|e| e.to_string())?,
            "csv" => export_history_entry_csv(entry),
            "txt" => export_history_entry_txt(entry),
            other => return Err(format!("Unsupported export format: {other}")),
        };

        fs::write(&target_path, content).map_err(|e| e.to_string())?;
        logging::write_log(
            "INFO",
            &format!("Exported report '{entry_id}' to '{target_path}'"),
        );
        Ok(())
    })
    .await
    .map_err(|e| format!("Failed to export report: {e}"))?
}

// ============================================================
// Phase 3: Archive Versioning, Offline Drive Catalog & Bit-Rot Audit
// ============================================================

#[tauri::command]
pub async fn list_archived_versions(destination: String) -> Result<Vec<ArchivedVersion>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_list_archived_versions(Path::new(&destination)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to list archived versions: {e}"))?
}

#[tauri::command]
pub async fn restore_archived_version(
    archive_file_path: String,
    target_root: String,
    relative_path: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let restored = core_restore_archived_version(
            Path::new(&archive_file_path),
            Path::new(&target_root),
            &relative_path,
        )
        .map_err(|e| e.to_string())?;
        let out = restored.to_string_lossy().into_owned();
        logging::write_log("INFO", &format!("Restored archived version to '{out}'"));
        Ok(out)
    })
    .await
    .map_err(|e| format!("Failed to restore archived version: {e}"))?
}

#[tauri::command]
pub async fn list_catalog_drives() -> Result<Vec<CatalogDriveRecord>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let live = brosync_core::list_mounted_drives();
        core_list_catalog_drives(&default_catalog_db_path(), &live).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to list catalog drives: {e}"))?
}

#[tauri::command]
pub async fn index_drive_now(
    mount_point: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);
    let cancel_flag = Arc::clone(&state.cancel_flag);

    tauri::async_runtime::spawn_blocking(move || {
        let drives = brosync_core::list_mounted_drives();
        let (drive, rel_subpath) = split_path_into_drive_and_relative(&mount_point, &drives)
            .ok_or_else(|| format!("Drive at '{mount_point}' is not currently mounted"))?;
        if drive.uuid.is_none() {
            return Err(format!(
                "Drive '{}' has no stable partition UUID and cannot be cataloged",
                drive.name
            ));
        }

        let ignore = IgnoreMatcher::from_patterns(&[], true).map_err(|e| e.to_string())?;
        let scan = brosync_core::scanner::scan_directory(
            Path::new(&mount_point),
            &ignore,
            ScanPhase::ScanningDestination,
            &cancel_flag,
            &mut |_| {},
        )
        .map_err(|e| e.to_string())?;

        let files: Vec<_> = scan.files.into_values().collect();
        let count = index_drive_snapshot(&default_catalog_db_path(), &drive, &rel_subpath, &files)
            .map_err(|e| e.to_string())?;
        logging::write_log(
            "INFO",
            &format!("Indexed {} files on drive '{}'", count, drive.name),
        );
        Ok(count)
    })
    .await
    .map_err(|e| format!("Indexing task failed: {e}"))?
}

#[tauri::command]
pub async fn verify_drive_integrity(
    drive_uuid: String,
    drive_label: String,
    mount_point: String,
    seed_missing_hashes: bool,
    on_progress: Channel<ScrubProgressEvent>,
    state: State<'_, AppState>,
) -> Result<DriveScrubReport, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);
    let _inhibitor = SleepInhibitor::acquire(
        state.prevent_sleep.load(Ordering::Relaxed),
        "Verifying drive integrity (BLAKE3 scrub)",
    );
    let cancel_flag = Arc::clone(&state.cancel_flag);

    tauri::async_runtime::spawn_blocking(move || {
        let report = core_verify_drive_integrity(
            &default_catalog_db_path(),
            &drive_uuid,
            &drive_label,
            Path::new(&mount_point),
            seed_missing_hashes,
            &cancel_flag,
            |evt| {
                let _ = on_progress.send(evt);
            },
        )
        .map_err(|e| e.to_string())?;
        logging::write_log(
            "INFO",
            &format!(
                "Drive integrity audit '{}': ok={}, corrupted={}, modified={}, missing={}, newly_hashed={}",
                drive_label,
                report.verified_ok,
                report.corrupted_count,
                report.modified_count,
                report.missing_count,
                report.newly_hashed_count
            ),
        );
        Ok(report)
    })
    .await
    .map_err(|e| format!("Integrity audit task failed: {e}"))?
}

#[tauri::command]
pub async fn export_scrub_report(
    report: DriveScrubReport,
    format: String,
    target_path: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let content = match format.to_lowercase().as_str() {
            "json" => serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
            "txt" => {
                let mut out = format!(
                    "BroSync Cold-Storage Integrity Audit (BLAKE3)\nDrive: {} ({})\nDuration: {} ms\nBytes Verified: {}\nSummary: OK={}, NewlyHashed={}, Corrupted={}, Modified={}, Missing={}, Unreadable={}\n\n",
                    report.drive_label,
                    report.drive_uuid,
                    report.duration_ms,
                    report.bytes_verified,
                    report.verified_ok,
                    report.newly_hashed_count,
                    report.corrupted_count,
                    report.modified_count,
                    report.missing_count,
                    report.unreadable_count
                );
                if report.issues.is_empty() {
                    out.push_str("No integrity issues detected.\n");
                } else {
                    for iss in &report.issues {
                        out.push_str(&format!(
                            "[{:?}] {} — {}\n",
                            iss.status, iss.relative_path, iss.message
                        ));
                    }
                }
                out
            }
            other => return Err(format!("Unsupported audit export format: {other}")),
        };
        fs::write(&target_path, content).map_err(|e| e.to_string())?;
        logging::write_log(
            "INFO",
            &format!("Exported integrity audit report to '{target_path}'"),
        );
        Ok(())
    })
    .await
    .map_err(|e| format!("Export audit report task failed: {e}"))?
}

#[tauri::command]
pub async fn search_catalog(
    query: String,
    drive_uuid: Option<String>,
) -> Result<Vec<CatalogSearchHit>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let live = brosync_core::list_mounted_drives();
        core_search_catalog(
            &default_catalog_db_path(),
            &query,
            drive_uuid.as_deref(),
            &live,
            200,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Catalog search failed: {e}"))?
}

#[tauri::command]
pub async fn find_cross_drive_duplicates(
    min_size_bytes: Option<u64>,
) -> Result<Vec<CrossDriveDuplicateGroup>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let live = brosync_core::list_mounted_drives();
        core_find_dupes(
            &default_catalog_db_path(),
            min_size_bytes.unwrap_or(1024 * 1024),
            &live,
            100,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Duplicate search failed: {e}"))?
}

#[tauri::command]
pub async fn remove_catalog_drive(drive_uuid: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_remove_catalog_drive(&default_catalog_db_path(), &drive_uuid)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to remove catalog drive: {e}"))?
}

// ============================================================
// Phase 4 & v1.3: Vault Decryption & OS Keyring Bridge
// ============================================================

#[tauri::command]
pub async fn decrypt_vault_path(
    input_path: String,
    output_dir: String,
    passphrase: String,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let count = brosync_core::decrypt_path(
            Path::new(&input_path),
            Path::new(&output_dir),
            &passphrase,
        )
        .map_err(|e| e.to_string())?;
        logging::write_log(
            "INFO",
            &format!("Decrypted {count} vault file(s) from '{input_path}' into '{output_dir}'"),
        );
        Ok(count)
    })
    .await
    .map_err(|e| format!("Decryption task failed: {e}"))?
}

#[tauri::command]
pub fn is_keyring_available() -> bool {
    core_is_keyring_available()
}

#[tauri::command]
pub async fn store_profile_passphrase(profile_id: String, passphrase: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_store_passphrase(&profile_id, &passphrase).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Keyring store task failed: {e}"))?
}

#[tauri::command]
pub async fn get_profile_passphrase(profile_id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_get_passphrase(&profile_id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Keyring lookup task failed: {e}"))?
}

#[tauri::command]
pub async fn delete_profile_passphrase(profile_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        core_delete_passphrase(&profile_id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Keyring delete task failed: {e}"))?
}
