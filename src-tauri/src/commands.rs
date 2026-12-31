use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use brosync_core::{
    append_history, clear_history as core_clear_history, default_catalog_db_path,
    default_history_path, default_profiles_path, delete_profile as core_delete_profile,
    export_history_entry_csv, export_history_entry_json, export_history_entry_txt,
    find_cross_drive_duplicates as core_find_dupes, generate_history_id, index_drive_snapshot,
    list_archived_versions as core_list_archived_versions,
    list_catalog_drives as core_list_catalog_drives, load_history, load_profiles,
    mark_profile_synced, remove_catalog_drive as core_remove_catalog_drive, resolve_profile,
    restore_archived_version as core_restore_archived_version,
    search_catalog as core_search_catalog, split_path_into_drive_and_relative, upsert_profile,
    ArchivedVersion, BackupProfile, CatalogDriveRecord, CatalogSearchHit, CompareMethod,
    CrossDriveDuplicateGroup, DiskSpace, DriveInfo, IgnoreMatcher, ResolvedProfile, ScanPhase,
    ScanProgressEvent, ScanRequest, ScanResult, SyncHistoryEntry, SyncProgressEvent, SyncReport,
    SyncRequest, DEFAULT_IGNORE_PATTERNS,
};
use tauri::ipc::Channel;
use tauri::State;

use crate::logging;

pub struct AppState {
    pub cancel_flag: Arc<AtomicBool>,
    pub is_busy: Arc<AtomicBool>,
    pub last_scan_id: Arc<Mutex<Option<String>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            is_busy: Arc::new(AtomicBool::new(false)),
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
pub fn get_default_ignore_patterns() -> Vec<String> {
    DEFAULT_IGNORE_PATTERNS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

#[tauri::command]
pub fn get_logs_path() -> String {
    logging::log_file_path().to_string_lossy().into_owned()
}

#[tauri::command]
pub async fn scan_and_diff(
    request: ScanRequest,
    on_progress: Channel<ScanProgressEvent>,
    state: State<'_, AppState>,
) -> Result<ScanResult, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);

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

fn auto_index_destination_drive(dest_path: &str) {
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
        let files: Vec<_> = scan.files.into_values().collect();
        if let Ok(indexed) =
            index_drive_snapshot(&default_catalog_db_path(), &drive, &rel_subpath, &files)
        {
            logging::write_log(
                "INFO",
                &format!(
                    "Offline catalog indexed {} files for drive '{}' (subpath='{}')",
                    indexed, drive.name, rel_subpath
                ),
            );
        }
    }
}

#[tauri::command]
pub async fn execute_sync(
    request: SyncRequest,
    on_progress: Channel<SyncProgressEvent>,
    state: State<'_, AppState>,
) -> Result<SyncReport, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);

    let cancel_flag = Arc::clone(&state.cancel_flag);
    let req_clone = request.clone();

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
        brosync_core::execute_sync(&request, &cancel_flag, |evt| {
            let _ = on_progress.send(evt);
        })
    })
    .await
    .map_err(|e| format!("Sync task failed: {e}"))?
    .map_err(|e| {
        logging::write_log("ERROR", &format!("Sync failed: {e}"));
        e.to_string()
    })?;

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
        // Refresh offline SQLite drive catalog in background thread so sync UI returns immediately
        let dest_for_catalog = req_clone.destination.clone();
        std::thread::spawn(move || {
            auto_index_destination_drive(&dest_for_catalog);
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
pub fn cancel_operation(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_flag.store(true, Ordering::SeqCst);
    logging::write_log("WARN", "Cancellation requested by user");
    Ok(())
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
pub async fn save_profile(mut profile: BackupProfile) -> Result<ResolvedProfile, String> {
    tauri::async_runtime::spawn_blocking(move || {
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
        Ok(resolve_profile(&saved, &drives))
    })
    .await
    .map_err(|e| format!("Failed to save profile: {e}"))?
}

#[tauri::command]
pub async fn delete_profile(id: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let removed =
            core_delete_profile(&default_profiles_path(), &id).map_err(|e| e.to_string())?;
        if removed {
            logging::write_log("INFO", &format!("Deleted backup profile '{id}'"));
        }
        Ok(removed)
    })
    .await
    .map_err(|e| format!("Failed to delete profile: {e}"))?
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
// Phase 3: Archive Versioning & Offline Drive Catalog Commands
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
            min_size_bytes.unwrap_or(1024 * 1024), // default 1 MiB+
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
// Phase 4: Zero-Knowledge Vault Decryption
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
