use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use brosync_core::{
    DiskSpace, DriveInfo, ScanProgressEvent, ScanRequest, ScanResult, SyncProgressEvent,
    SyncReport, SyncRequest, DEFAULT_IGNORE_PATTERNS,
};
use tauri::ipc::Channel;
use tauri::State;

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
pub async fn scan_and_diff(
    request: ScanRequest,
    on_progress: Channel<ScanProgressEvent>,
    state: State<'_, AppState>,
) -> Result<ScanResult, String> {
    let _guard = BusyGuard::acquire(&state.is_busy)?;
    state.cancel_flag.store(false, Ordering::SeqCst);

    let cancel_flag = Arc::clone(&state.cancel_flag);
    let last_scan_id = Arc::clone(&state.last_scan_id);

    let result = tauri::async_runtime::spawn_blocking(move || {
        brosync_core::scan_and_diff(&request, &cancel_flag, |evt| {
            let _ = on_progress.send(evt);
        })
    })
    .await
    .map_err(|e| format!("Scan task failed: {e}"))?
    .map_err(|e| e.to_string())?;

    if let Ok(mut guard) = last_scan_id.lock() {
        *guard = Some(result.scan_id.clone());
    }

    Ok(result)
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

    tauri::async_runtime::spawn_blocking(move || {
        brosync_core::execute_sync(&request, &cancel_flag, |evt| {
            let _ = on_progress.send(evt);
        })
    })
    .await
    .map_err(|e| format!("Sync task failed: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_operation(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_flag.store(true, Ordering::SeqCst);
    Ok(())
}
