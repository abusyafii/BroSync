use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
#[cfg(target_os = "linux")]
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use filetime::{set_file_mtime, FileTime};
use serde::{Deserialize, Serialize};

use crate::crypto::{
    encrypt_file_atomic, encrypted_dest_path, ensure_or_verify_vault_canary, ENCRYPTED_EXT,
};
use crate::differ::{compute_blake3_file, validate_source_dest_paths};
use crate::drives::{
    get_disk_space, is_mtp_path, is_network_path, list_mounted_drives,
    split_path_into_drive_and_relative,
};
use crate::models::{
    ActionLogItem, ActionLogOutcome, CoreError, FailedItem, SymlinkPolicy, SyncActionItem,
    SyncActionKind, SyncMode, SyncProgressEvent, SyncReport, SyncRequest, SyncStage,
};
use crate::versioning::{archive_existing_file, current_snapshot_id, prune_archive};

/// Thread-safe Pause/Resume gate for active sync operations.
#[derive(Default)]
pub struct PauseController {
    paused: Mutex<bool>,
    condvar: Condvar,
}

impl PauseController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pause(&self) {
        if let Ok(mut g) = self.paused.lock() {
            *g = true;
        }
    }

    pub fn resume(&self) {
        if let Ok(mut g) = self.paused.lock() {
            *g = false;
            self.condvar.notify_all();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.lock().map(|g| *g).unwrap_or(false)
    }

    /// Blocks while paused; wakes immediately on resume or cancellation.
    /// Returns `Ok(duration_paused)` or `Err(CoreError::Cancelled)` if cancelled while paused.
    pub fn wait_if_paused(&self, cancel_flag: &AtomicBool) -> Result<Duration, CoreError> {
        let mut guard = self.paused.lock().unwrap();
        if !*guard {
            return Ok(Duration::ZERO);
        }
        let began = Instant::now();
        while *guard {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            let (next_g, _) = self
                .condvar
                .wait_timeout(guard, Duration::from_millis(80))
                .unwrap();
            guard = next_g;
        }
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        Ok(began.elapsed())
    }
}

fn run_sync_hook(
    cmd_str: &str,
    hook_label: &str,
    src_root: &Path,
    dst_root: &Path,
    mode: SyncMode,
) -> Result<(), CoreError> {
    let trimmed = cmd_str.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let mode_str = match mode {
        SyncMode::SafeCopy => "safeCopy",
        SyncMode::Mirror => "mirror",
    };

    #[cfg(unix)]
    let out = Command::new("sh")
        .arg("-c")
        .arg(trimmed)
        .env("BROSYNC_SOURCE", src_root)
        .env("BROSYNC_DEST", dst_root)
        .env("BROSYNC_MODE", mode_str)
        .output()?;

    #[cfg(windows)]
    let out = Command::new("cmd")
        .args(["/C", trimmed])
        .env("BROSYNC_SOURCE", src_root)
        .env("BROSYNC_DEST", dst_root)
        .env("BROSYNC_MODE", mode_str)
        .output()?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(CoreError::Other(format!(
            "{hook_label} hook exited with status {}: {stderr}",
            out.status
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn copy_preserved_symlink(src_path: &Path, dst_path: &Path) -> Result<u64, CoreError> {
    let target = fs::read_link(src_path)?;
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::symlink_metadata(dst_path).is_ok() {
        let _ = fs::remove_file(dst_path);
    }
    std::os::unix::fs::symlink(&target, dst_path)?;
    Ok(target.to_string_lossy().len() as u64)
}

#[cfg(not(unix))]
fn copy_preserved_symlink(_src_path: &Path, _dst_path: &Path) -> Result<u64, CoreError> {
    Err(CoreError::Other(
        "Symlink preservation requires a POSIX filesystem".to_string(),
    ))
}

const COPY_BUF_SIZE: usize = 256 * 1024; // 256 KB sequential streaming buffer
const CIRCUIT_BREAKER_THRESHOLD: usize = 5;
const DEFAULT_RESUMABLE_THRESHOLD: u64 = 100 * 1024 * 1024; // 100 MiB
const DEFAULT_RESUME_CHUNK_SIZE: u64 = 16 * 1024 * 1024; // 16 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResumeSidecar {
    source_size: u64,
    source_mtime: i64,
    chunk_size_bytes: u64,
    bytes_written: u64,
    chunk_hashes: Vec<String>,
}

#[derive(Debug)]
struct CopyOutcome {
    bytes_total: u64,
    resumed: bool,
    verified: bool,
    verified_hash: Option<String>,
    encrypted: bool,
}

fn hex_digest(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

enum CopyCallbackEvent {
    Chunk(u64),
    ResumedOffset(u64),
    Verifying,
}

/// Thread-safe Token-Bucket I/O rate limiter (`max_bytes_per_sec`).
struct RateLimiter {
    rate_bytes_per_sec: f64,
    burst_bytes: f64,
    state: Mutex<(f64, Instant)>,
}

impl RateLimiter {
    fn new(max_bytes_per_sec: u64) -> Self {
        let rate = max_bytes_per_sec.max(64 * 1024) as f64;
        // Allow up to 0.25s burst (minimum 256 KB) for smooth streaming
        let burst = (rate * 0.25).max(COPY_BUF_SIZE as f64);
        Self {
            rate_bytes_per_sec: rate,
            burst_bytes: burst,
            state: Mutex::new((burst, Instant::now())),
        }
    }

    fn acquire(&self, bytes: u64, cancel_flag: &AtomicBool) {
        let mut remaining = bytes;
        while remaining > 0 {
            if cancel_flag.load(Ordering::Relaxed) {
                return;
            }
            // Never request more than burst_bytes at once so acquire() can never deadlock.
            let step_u64 = remaining.min(self.burst_bytes as u64).max(1);
            let needed = step_u64 as f64;
            loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    return;
                }
                let sleep_for = {
                    let mut guard = self.state.lock().unwrap();
                    let now = Instant::now();
                    let elapsed = now.duration_since(guard.1).as_secs_f64();
                    guard.0 = (guard.0 + elapsed * self.rate_bytes_per_sec).min(self.burst_bytes);
                    guard.1 = now;

                    if guard.0 >= needed {
                        guard.0 -= needed;
                        None
                    } else {
                        let deficit = needed - guard.0;
                        let wait_secs = (deficit / self.rate_bytes_per_sec).min(0.15);
                        Some(Duration::from_secs_f64(wait_secs.max(0.002)))
                    }
                };
                match sleep_for {
                    None => break,
                    Some(dur) => std::thread::sleep(dur),
                }
            }
            remaining = remaining.saturating_sub(step_u64);
        }
    }
}

fn resolve_effective_workers(
    requested: Option<usize>,
    source_is_mtp: bool,
    dest_is_mtp: bool,
    dst_root: &Path,
    copy_count: usize,
) -> usize {
    if source_is_mtp || dest_is_mtp || copy_count <= 1 {
        return 1;
    }
    if let Some(n) = requested {
        return n.clamp(1, 4);
    }
    // Auto storage-aware concurrency: 1 worker for HDDs, 3 workers for external SSD/NVMe bursts
    if copy_count >= 8 {
        let drives = list_mounted_drives();
        if let Some((drive, _)) =
            split_path_into_drive_and_relative(&dst_root.to_string_lossy(), &drives)
        {
            if drive.is_rotational == Some(false) {
                return 3;
            }
        }
    }
    1
}

fn is_protected_mirror_root(canonical_dest: &Path) -> bool {
    if canonical_dest == Path::new("/") {
        return true;
    }
    if let Ok(home) = std::env::var("HOME") {
        if let Ok(canon_home) = fs::canonicalize(&home) {
            if canonical_dest == canon_home {
                return true;
            }
        }
    }
    false
}

#[cfg(unix)]
fn is_fatal_device_error(err: &std::io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(libc::ENODEV)
            | Some(libc::EIO)
            | Some(libc::EROFS)
            | Some(libc::ENXIO)
            | Some(libc::ESHUTDOWN)
            | Some(libc::ENOTCONN)
    )
}

#[cfg(not(unix))]
fn is_fatal_device_error(_err: &std::io::Error) -> bool {
    false
}

fn temp_file_path(dest_file: &Path) -> PathBuf {
    let file_name = dest_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    dest_file.with_file_name(format!(".brosync.{file_name}.tmp"))
}

fn part_file_path(dest_file: &Path) -> PathBuf {
    let file_name = dest_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    dest_file.with_file_name(format!(".brosync.{file_name}.part"))
}

fn resume_sidecar_path(dest_file: &Path) -> PathBuf {
    let file_name = dest_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    dest_file.with_file_name(format!(".brosync.{file_name}.resume.json"))
}

fn prune_empty_parents(mut dir: Option<&Path>, stop_at: &Path) {
    while let Some(d) = dir {
        if d == stop_at || !d.starts_with(stop_at) {
            break;
        }
        match fs::remove_dir(d) {
            Ok(()) => dir = d.parent(),
            Err(_) => break,
        }
    }
}

fn flush_destination_fs(dest_root: &Path) {
    if is_mtp_path(dest_root) || is_network_path(dest_root) {
        return;
    }
    #[cfg(target_os = "linux")]
    if let Ok(dir_file) = File::open(dest_root) {
        unsafe {
            libc::syncfs(dir_file.as_raw_fd());
        }
    }
}

fn hash_file_range(path: &Path, start: u64, len: u64) -> Result<String, CoreError> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut remaining = len;

    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read])?;
        if n == 0 {
            return Err(CoreError::Other("Unexpected EOF while verifying resume chunk".to_string()));
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn save_resume_sidecar(path: &Path, sidecar: &ResumeSidecar) -> Result<(), CoreError> {
    let json = serde_json::to_string(sidecar)
        .map_err(|e| CoreError::Other(format!("Failed to serialize resume sidecar: {e}")))?;
    fs::write(path, json)?;
    Ok(())
}

fn try_validate_resume_state(
    part_path: &Path,
    sidecar_path: &Path,
    src_size: u64,
    src_mtime: i64,
) -> Option<ResumeSidecar> {
    if !part_path.exists() || !sidecar_path.exists() {
        return None;
    }
    let raw = fs::read_to_string(sidecar_path).ok()?;
    let sidecar: ResumeSidecar = serde_json::from_str(&raw).ok()?;

    if sidecar.source_size != src_size
        || (sidecar.source_mtime - src_mtime).abs() > 2
        || sidecar.chunk_size_bytes == 0
        || sidecar.bytes_written == 0
        || sidecar.bytes_written > src_size
        || sidecar.chunk_hashes.is_empty()
    {
        return None;
    }

    let part_meta = fs::metadata(part_path).ok()?;
    if part_meta.len() < sidecar.bytes_written {
        return None;
    }

    // Verify the last completed chunk's BLAKE3 digest in .part
    let completed_chunks = sidecar.chunk_hashes.len() as u64;
    let verified_offset = completed_chunks.saturating_mul(sidecar.chunk_size_bytes);
    if verified_offset == 0 || verified_offset > sidecar.bytes_written {
        return None;
    }
    let last_chunk_start = verified_offset - sidecar.chunk_size_bytes;
    let expected_hash = sidecar.chunk_hashes.last()?;
    let actual_hash = hash_file_range(part_path, last_chunk_start, sidecar.chunk_size_bytes).ok()?;
    if &actual_hash != expected_hash {
        return None;
    }

    Some(ResumeSidecar {
        bytes_written: verified_offset,
        ..sidecar
    })
}

fn compute_required_free_bytes(
    src_root: &Path,
    dst_root: &Path,
    copy_actions: &[&SyncActionItem],
    perm_delete_actions: &[&SyncActionItem],
    archive_before_overwrite: bool,
) -> (u64, u64) {
    let mut total_transfer: u64 = 0;
    let mut net_delta: i128 = 0;
    let mut max_overwrite_size: u64 = 0;

    for del in perm_delete_actions {
        if let Ok(meta) = fs::metadata(dst_root.join(&del.relative_path)) {
            net_delta -= meta.len() as i128;
        }
    }

    for item in copy_actions {
        let src_sz = fs::metadata(src_root.join(&item.relative_path))
            .map(|m| m.len())
            .unwrap_or_else(|_| item.expected_src_size.unwrap_or(0));
        total_transfer = total_transfer.saturating_add(src_sz);

        match item.action {
            SyncActionKind::CopyNew => {
                net_delta += src_sz as i128;
            }
            SyncActionKind::OverwriteModified => {
                if archive_before_overwrite {
                    // Archived old file remains on the same drive inside BroSync Archive
                    net_delta += src_sz as i128;
                } else {
                    let dst_sz = fs::metadata(dst_root.join(&item.relative_path))
                        .map(|m| m.len())
                        .unwrap_or(0);
                    net_delta += (src_sz as i128) - (dst_sz as i128);
                    if src_sz > max_overwrite_size {
                        max_overwrite_size = src_sz;
                    }
                }
            }
            SyncActionKind::DeleteDestOnly | SyncActionKind::MoveRenamed => {}
        }
    }

    let positive_delta = if net_delta > 0 { net_delta as u64 } else { 0 };
    let required = positive_delta.saturating_add(max_overwrite_size);
    (total_transfer, required)
}

fn atomic_copy_small_file<F>(
    src_path: &Path,
    dst_path: &Path,
    verify_after_copy: bool,
    cancel_flag: &AtomicBool,
    on_event: &mut F,
) -> Result<CopyOutcome, CoreError>
where
    F: FnMut(CopyCallbackEvent),
{
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let src_meta = fs::metadata(src_path)?;
    let src_mtime = src_meta.modified().ok().map(FileTime::from_system_time);

    let mut reader = File::open(src_path)?;
    let tmp_path = temp_file_path(dst_path);

    let copy_res: Result<CopyOutcome, CoreError> = (|| {
        let mut writer = File::create(&tmp_path)?;
        let mut buf = vec![0u8; COPY_BUF_SIZE];
        let mut written_total: u64 = 0;
        let mut src_hasher = if verify_after_copy {
            Some(blake3::Hasher::new())
        } else {
            None
        };

        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            if let Some(h) = src_hasher.as_mut() {
                h.update(&buf[..n]);
            }
            written_total = written_total.saturating_add(n as u64);
            on_event(CopyCallbackEvent::Chunk(n as u64));
        }

        let _ = writer.sync_data();
        drop(writer);

        let mut verified = false;
        let mut verified_hash = None;
        if let Some(h) = src_hasher {
            on_event(CopyCallbackEvent::Verifying);
            let expected = *h.finalize().as_bytes();
            let actual = compute_blake3_file(&tmp_path, cancel_flag)?;
            if actual != expected {
                return Err(CoreError::VerificationFailed(
                    dst_path.display().to_string(),
                ));
            }
            verified = true;
            verified_hash = Some(hex_digest(&actual));
        }

        if let Some(mtime) = src_mtime {
            let _ = set_file_mtime(&tmp_path, mtime);
        }

        fs::rename(&tmp_path, dst_path)?;
        Ok(CopyOutcome {
            bytes_total: written_total,
            resumed: false,
            verified,
            verified_hash,
            encrypted: false,
        })
    })();

    if copy_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    copy_res
}

fn resumable_copy_large_file<F>(
    src_path: &Path,
    dst_path: &Path,
    chunk_size: u64,
    verify_after_copy: bool,
    cancel_flag: &AtomicBool,
    on_event: &mut F,
) -> Result<CopyOutcome, CoreError>
where
    F: FnMut(CopyCallbackEvent),
{
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let src_meta = fs::metadata(src_path)?;
    let src_size = src_meta.len();
    let src_mtime_ft = src_meta.modified().ok().map(FileTime::from_system_time);
    let src_mtime_secs = src_meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let part_path = part_file_path(dst_path);
    let sidecar_path = resume_sidecar_path(dst_path);

    let mut sidecar = if let Some(valid) =
        try_validate_resume_state(&part_path, &sidecar_path, src_size, src_mtime_secs)
    {
        valid
    } else {
        let _ = fs::remove_file(&part_path);
        let _ = fs::remove_file(&sidecar_path);
        ResumeSidecar {
            source_size: src_size,
            source_mtime: src_mtime_secs,
            chunk_size_bytes: chunk_size,
            bytes_written: 0,
            chunk_hashes: Vec::new(),
        }
    };

    let resumed = sidecar.bytes_written > 0;

    let mut reader = File::open(src_path)?;
    let mut writer = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&part_path)?;

    if resumed {
        writer.set_len(sidecar.bytes_written)?;
        writer.seek(SeekFrom::Start(sidecar.bytes_written))?;
        reader.seek(SeekFrom::Start(sidecar.bytes_written))?;
        on_event(CopyCallbackEvent::ResumedOffset(sidecar.bytes_written));
    } else {
        writer.set_len(0)?;
        writer.seek(SeekFrom::Start(0))?;
    }

    let mut buf = vec![0u8; COPY_BUF_SIZE];
    let mut chunk_hasher = blake3::Hasher::new();
    let mut bytes_in_current_chunk: u64 = 0;

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = writer.sync_data();
            // Intentionally keep .part and .resume.json so the next sync resumes cleanly!
            return Err(CoreError::Cancelled);
        }

        let remaining_in_chunk = sidecar
            .chunk_size_bytes
            .saturating_sub(bytes_in_current_chunk);
        let read_cap = (remaining_in_chunk as usize).min(buf.len()).max(1);
        let n = reader.read(&mut buf[..read_cap])?;
        if n == 0 {
            break;
        }

        writer.write_all(&buf[..n])?;
        chunk_hasher.update(&buf[..n]);
        bytes_in_current_chunk = bytes_in_current_chunk.saturating_add(n as u64);
        sidecar.bytes_written = sidecar.bytes_written.saturating_add(n as u64);
        on_event(CopyCallbackEvent::Chunk(n as u64));

        if bytes_in_current_chunk >= sidecar.chunk_size_bytes {
            let digest = chunk_hasher.finalize().to_hex().to_string();
            sidecar.chunk_hashes.push(digest);
            let _ = save_resume_sidecar(&sidecar_path, &sidecar);
            chunk_hasher = blake3::Hasher::new();
            bytes_in_current_chunk = 0;
        }
    }

    let _ = writer.sync_data();
    drop(writer);
    drop(reader);

    let mut verified = false;
    let mut verified_hash = None;
    if verify_after_copy {
        on_event(CopyCallbackEvent::Verifying);
        let src_hash = compute_blake3_file(src_path, cancel_flag)?;
        let dst_hash = compute_blake3_file(&part_path, cancel_flag)?;
        if src_hash != dst_hash {
            let _ = fs::remove_file(&part_path);
            let _ = fs::remove_file(&sidecar_path);
            return Err(CoreError::VerificationFailed(
                dst_path.display().to_string(),
            ));
        }
        verified = true;
        verified_hash = Some(hex_digest(&dst_hash));
    }

    if let Some(mtime) = src_mtime_ft {
        let _ = set_file_mtime(&part_path, mtime);
    }

    fs::rename(&part_path, dst_path)?;
    let _ = fs::remove_file(&sidecar_path);

    Ok(CopyOutcome {
        bytes_total: sidecar.bytes_written,
        resumed,
        verified,
        verified_hash,
        encrypted: false,
    })
}

pub fn execute_sync<F>(
    request: &SyncRequest,
    cancel_flag: &AtomicBool,
    on_progress: F,
) -> Result<SyncReport, CoreError>
where
    F: FnMut(SyncProgressEvent) + Send,
{
    execute_sync_with_options(
        request,
        DEFAULT_RESUMABLE_THRESHOLD,
        DEFAULT_RESUME_CHUNK_SIZE,
        cancel_flag,
        None,
        on_progress,
    )
}

pub fn execute_sync_controlled<F>(
    request: &SyncRequest,
    cancel_flag: &AtomicBool,
    pause_ctrl: Option<&PauseController>,
    on_progress: F,
) -> Result<SyncReport, CoreError>
where
    F: FnMut(SyncProgressEvent) + Send,
{
    execute_sync_with_options(
        request,
        DEFAULT_RESUMABLE_THRESHOLD,
        DEFAULT_RESUME_CHUNK_SIZE,
        cancel_flag,
        pause_ctrl,
        on_progress,
    )
}

fn execute_sync_with_options<F>(
    request: &SyncRequest,
    resumable_threshold: u64,
    resume_chunk_size: u64,
    cancel_flag: &AtomicBool,
    pause_ctrl: Option<&PauseController>,
    mut on_progress: F,
) -> Result<SyncReport, CoreError>
where
    F: FnMut(SyncProgressEvent) + Send,
{
    let start = Instant::now();
    let paused_ms_total = AtomicU64::new(0);
    let src_root = Path::new(&request.source);
    let dst_root = Path::new(&request.destination);

    validate_source_dest_paths(src_root, dst_root)?;
    let canon_dst = fs::canonicalize(dst_root)?;

    // Optional Pre-Sync Hook
    if let Some(pre_cmd) = request.pre_sync_hook.as_deref() {
        run_sync_hook(pre_cmd, "Pre-sync", src_root, dst_root, request.mode)?;
    }

    // Verify or initialize Vault Canary when encryption is enabled so mismatched passphrases fail fast
    if let Some(pass) = request.encrypt_passphrase.as_deref().filter(|p| !p.is_empty()) {
        ensure_or_verify_vault_canary(dst_root, pass)?;
    }

    let has_deletions = request
        .actions
        .iter()
        .any(|a| a.action == SyncActionKind::DeleteDestOnly);

    if has_deletions && request.mode == SyncMode::Mirror && is_protected_mirror_root(&canon_dst) {
        return Err(CoreError::ProtectedMirrorTarget(
            canon_dst.display().to_string(),
        ));
    }

    let source_is_mtp = is_mtp_path(src_root);
    let dest_is_mtp = is_mtp_path(dst_root);
    let archive_snapshot_id = if request.archive_before_overwrite && !dest_is_mtp {
        Some(current_snapshot_id())
    } else {
        None
    };

    let mut moves: Vec<&SyncActionItem> = Vec::new();
    let mut perm_deletes: Vec<&SyncActionItem> = Vec::new();
    let mut trash_deletes: Vec<&SyncActionItem> = Vec::new();
    let mut copies: Vec<&SyncActionItem> = Vec::new();

    for item in &request.actions {
        match item.action {
            SyncActionKind::MoveRenamed => moves.push(item),
            SyncActionKind::CopyNew | SyncActionKind::OverwriteModified => copies.push(item),
            SyncActionKind::DeleteDestOnly => {
                if request.mode == SyncMode::Mirror {
                    if request.use_trash || archive_snapshot_id.is_some() {
                        trash_deletes.push(item);
                    } else {
                        perm_deletes.push(item);
                    }
                }
            }
        }
    }

    let (total_transfer_bytes, required_free_bytes) = compute_required_free_bytes(
        src_root,
        dst_root,
        &copies,
        &perm_deletes,
        archive_snapshot_id.is_some(),
    );

    if let Ok(space) = get_disk_space(dst_root) {
        if space.total_bytes > 0 && required_free_bytes > space.free_bytes {
            return Err(CoreError::InsufficientSpace {
                needed: required_free_bytes,
                available: space.free_bytes,
            });
        }
    }

    let total_files = moves.len() + perm_deletes.len() + copies.len() + trash_deletes.len();
    let mut report = SyncReport::default();
    let mut completed_files: usize = 0;
    let mut bytes_transferred: u64 = 0;
    let mut session_bytes_transferred: u64 = 0;
    let mut consecutive_io_errors: usize = 0;
    let mut last_emit = Instant::now();

    let emit_progress = |on_progress: &mut F,
                         stage: SyncStage,
                         current_file: &str,
                         completed: usize,
                         bytes: u64,
                         session_bytes: u64,
                         force: bool,
                         last_emit: &mut Instant| {
        if force || last_emit.elapsed().as_millis() >= 60 {
            let total_ms = start.elapsed().as_millis() as u64;
            let active_ms = total_ms.saturating_sub(paused_ms_total.load(Ordering::Relaxed));
            let elapsed_secs = (active_ms as f64 / 1000.0).max(0.001);
            let speed = if stage == SyncStage::Paused {
                0
            } else {
                (session_bytes as f64 / elapsed_secs) as u64
            };
            on_progress(SyncProgressEvent {
                stage,
                current_file: current_file.to_string(),
                completed_files: completed,
                total_files,
                bytes_transferred: bytes,
                total_bytes: total_transfer_bytes,
                speed_bytes_per_sec: speed,
            });
            *last_emit = Instant::now();
        }
    };

    let check_pause = |on_progress: &mut F,
                       current_file: &str,
                       completed: usize,
                       bytes: u64,
                       session_bytes: u64,
                       last_emit: &mut Instant|
     -> bool {
        if let Some(pc) = pause_ctrl {
            if pc.is_paused() {
                emit_progress(
                    on_progress,
                    SyncStage::Paused,
                    current_file,
                    completed,
                    bytes,
                    session_bytes,
                    true,
                    last_emit,
                );
                match pc.wait_if_paused(cancel_flag) {
                    Ok(dur) => {
                        paused_ms_total.fetch_add(dur.as_millis() as u64, Ordering::Relaxed);
                        return true;
                    }
                    Err(_) => return false,
                }
            }
        }
        true
    };

    let run_delete_batch = |batch: &[&SyncActionItem],
                            use_trash: bool,
                            current_bytes_transferred: u64,
                            current_session_bytes: u64,
                            report: &mut SyncReport,
                            completed_files: &mut usize,
                            consecutive_io_errors: &mut usize,
                            on_progress: &mut F,
                            last_emit: &mut Instant|
     -> bool {
        for item in batch {
            if cancel_flag.load(Ordering::Relaxed) {
                report.cancelled = true;
                return false;
            }
            if !dst_root.exists() {
                report.aborted_reason = Some(
                    "Destination drive disconnected or mount point vanished during sync"
                        .to_string(),
                );
                return false;
            }

            let src_path = src_root.join(&item.relative_path);
            if src_path.exists() {
                report.skipped_count += 1;
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Skipped,
                    bytes: 0,
                    verified: false,
                    verified_hash: None,
                    error: Some("File appeared in Source after scan".to_string()),
                });
                *completed_files += 1;
                continue;
            }

            let dst_path = dst_root.join(&item.relative_path);
            let dst_size = fs::metadata(&dst_path).map(|m| m.len()).unwrap_or(0);
            if !dst_path.exists() {
                report.skipped_count += 1;
                *completed_files += 1;
                continue;
            }

            emit_progress(
                on_progress,
                SyncStage::Deleting,
                &item.relative_path,
                *completed_files,
                current_bytes_transferred,
                current_session_bytes,
                false,
                last_emit,
            );

            let del_res: Result<bool, (String, bool)> = if let Some(snap_id) = &archive_snapshot_id {
                archive_existing_file(dst_root, &item.relative_path, snap_id)
                    .map(|_| true)
                    .map_err(|e| (format!("Archive before delete failed: {e}"), false))
            } else if use_trash {
                trash::delete(&dst_path)
                    .map(|_| false)
                    .map_err(|e| {
                        (
                            format!("Trash failed (permanent delete was NOT performed): {e}"),
                            false,
                        )
                    })
            } else {
                fs::remove_file(&dst_path)
                    .map(|_| false)
                    .map_err(|e| (e.to_string(), is_fatal_device_error(&e)))
            };

            match del_res {
                Ok(was_archived) => {
                    *consecutive_io_errors = 0;
                    report.deleted_count += 1;
                    if was_archived {
                        report.archived_count += 1;
                    }
                    report.action_logs.push(ActionLogItem {
                        relative_path: item.relative_path.clone(),
                        action: item.action,
                        outcome: ActionLogOutcome::Deleted,
                        bytes: dst_size,
                        verified: false,
                        verified_hash: None,
                        error: None,
                    });
                    prune_empty_parents(dst_path.parent(), dst_root);
                }
                Err((err_msg, fatal)) => {
                    *consecutive_io_errors += 1;
                    report.failed_items.push(FailedItem {
                        action: (*item).clone(),
                        error: err_msg.clone(),
                    });
                    report.action_logs.push(ActionLogItem {
                        relative_path: item.relative_path.clone(),
                        action: item.action,
                        outcome: ActionLogOutcome::Failed,
                        bytes: dst_size,
                        verified: false,
                        verified_hash: None,
                        error: Some(err_msg.clone()),
                    });
                    if fatal || *consecutive_io_errors >= CIRCUIT_BREAKER_THRESHOLD {
                        report.aborted_reason = Some(if fatal {
                            format!("Device I/O error aborted sync: {err_msg}")
                        } else {
                            format!(
                                "Sync aborted after {CIRCUIT_BREAKER_THRESHOLD} consecutive I/O failures (drive may be disconnected or read-only)"
                            )
                        });
                        return false;
                    }
                }
            }

            *completed_files += 1;
        }
        true
    };

    // Phase 0: Instant Move/Rename operations on destination drive
    for item in &moves {
        if cancel_flag.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        let Some(old_rel) = item.move_from_path.as_deref() else {
            report.skipped_count += 1;
            completed_files += 1;
            continue;
        };

        let old_dst = dst_root.join(old_rel);
        let new_dst = dst_root.join(&item.relative_path);
        let file_size = fs::metadata(&old_dst).map(|m| m.len()).unwrap_or(0);

        if !old_dst.is_file() || new_dst.exists() {
            report.skipped_count += 1;
            completed_files += 1;
            continue;
        }

        emit_progress(
            &mut on_progress,
            SyncStage::Moving,
            &format!("{old_rel} -> {}", item.relative_path),
            completed_files,
            bytes_transferred,
            session_bytes_transferred,
            false,
            &mut last_emit,
        );

        let move_res: Result<(), std::io::Error> = (|| {
            if let Some(parent) = new_dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&old_dst, &new_dst)?;
            Ok(())
        })();

        match move_res {
            Ok(()) => {
                consecutive_io_errors = 0;
                report.moved_count += 1;
                prune_empty_parents(old_dst.parent(), dst_root);
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Moved,
                    bytes: file_size,
                    verified: false,
                    verified_hash: None,
                    error: None,
                });
            }
            Err(io_err) => {
                let fatal = is_fatal_device_error(&io_err);
                let msg = io_err.to_string();
                consecutive_io_errors += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: msg.clone(),
                });
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Failed,
                    bytes: file_size,
                    verified: false,
                    verified_hash: None,
                    error: Some(msg.clone()),
                });
                if fatal || consecutive_io_errors >= CIRCUIT_BREAKER_THRESHOLD {
                    report.aborted_reason = Some(format!("Move/rename error aborted sync: {msg}"));
                    break;
                }
            }
        }
        completed_files += 1;
    }

    // Phase 1: Permanent deletions (if opted-in)
    if !report.cancelled && report.aborted_reason.is_none() && !perm_deletes.is_empty()
        && !run_delete_batch(
            &perm_deletes,
            false,
            bytes_transferred,
            session_bytes_transferred,
            &mut report,
            &mut completed_files,
            &mut consecutive_io_errors,
            &mut on_progress,
            &mut last_emit,
        )
    {
        report.bytes_transferred = bytes_transferred;
        report.duration_ms = start.elapsed().as_millis() as u64;
        return Ok(report);
    }

    let rate_limiter = request.max_bytes_per_sec.map(RateLimiter::new);
    let encrypt_pass = request
        .encrypt_passphrase
        .as_deref()
        .filter(|p| !p.is_empty());
    let effective_workers = resolve_effective_workers(
        request.parallel_workers,
        source_is_mtp,
        dest_is_mtp,
        dst_root,
        copies.len(),
    );

    // Phase 2: Sequential (HDD/MTP default) OR Adaptive Parallel (SSD) atomic / resumable / encrypted copies
    if effective_workers > 1 && !report.cancelled && report.aborted_reason.is_none() {
        let next_idx = AtomicUsize::new(0);
        let shared_completed = AtomicUsize::new(completed_files);
        let shared_bytes = AtomicU64::new(bytes_transferred);
        let shared_session_bytes = AtomicU64::new(session_bytes_transferred);
        let shared_consecutive_errors = AtomicUsize::new(consecutive_io_errors);
        let shared_aborted = AtomicBool::new(false);
        let report_mutex = Mutex::new(report);
        let progress_mutex = Mutex::new((&mut on_progress, last_emit));

        std::thread::scope(|scope| {
            for _ in 0..effective_workers {
                scope.spawn(|| loop {
                    if cancel_flag.load(Ordering::Relaxed)
                        || shared_aborted.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= copies.len() {
                        break;
                    }
                    let item = copies[idx];
                    if !dst_root.exists() {
                        shared_aborted.store(true, Ordering::SeqCst);
                        if let Ok(mut rep) = report_mutex.lock() {
                            rep.aborted_reason = Some(
                                "Destination drive disconnected or mount point vanished during sync"
                                    .to_string(),
                            );
                        }
                        break;
                    }

                    let src_path = src_root.join(&item.relative_path);
                    let dst_path = dst_root.join(&item.relative_path);

                    let Ok(src_meta) = fs::metadata(&src_path) else {
                        let err =
                            "Source file disappeared after scan (skipped safely)".to_string();
                        if let Ok(mut rep) = report_mutex.lock() {
                            rep.skipped_count += 1;
                            rep.failed_items.push(FailedItem {
                                action: (*item).clone(),
                                error: err.clone(),
                            });
                            rep.action_logs.push(ActionLogItem {
                                relative_path: item.relative_path.clone(),
                                action: item.action,
                                outcome: ActionLogOutcome::Skipped,
                                bytes: 0,
                                verified: false,
                                verified_hash: None,
                                error: Some(err),
                            });
                        }
                        shared_completed.fetch_add(1, Ordering::Relaxed);
                        continue;
                    };
                    if !src_meta.is_file() {
                        if let Ok(mut rep) = report_mutex.lock() {
                            rep.skipped_count += 1;
                        }
                        shared_completed.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }

                    // Stale-diff protection (matches sequential path)
                    if let Some(exp_size) = item.expected_src_size {
                        if src_meta.len() != exp_size {
                            let err =
                                "Source file changed since last scan; please re-scan".to_string();
                            if let Ok(mut rep) = report_mutex.lock() {
                                rep.skipped_count += 1;
                                rep.failed_items.push(FailedItem {
                                    action: (*item).clone(),
                                    error: err.clone(),
                                });
                                rep.action_logs.push(ActionLogItem {
                                    relative_path: item.relative_path.clone(),
                                    action: item.action,
                                    outcome: ActionLogOutcome::Skipped,
                                    bytes: src_meta.len(),
                                    verified: false,
                                    verified_hash: None,
                                    error: Some(err),
                                });
                            }
                            shared_completed.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                    }
                    if !source_is_mtp {
                        if let Some(exp_mtime) = item.expected_src_mtime {
                            let actual_mtime = src_meta
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            if (actual_mtime - exp_mtime).abs() > 2 {
                                let err = "Source file modified since last scan; please re-scan"
                                    .to_string();
                                if let Ok(mut rep) = report_mutex.lock() {
                                    rep.skipped_count += 1;
                                    rep.failed_items.push(FailedItem {
                                        action: (*item).clone(),
                                        error: err.clone(),
                                    });
                                    rep.action_logs.push(ActionLogItem {
                                        relative_path: item.relative_path.clone(),
                                        action: item.action,
                                        outcome: ActionLogOutcome::Skipped,
                                        bytes: src_meta.len(),
                                        verified: false,
                                        verified_hash: None,
                                        error: Some(err),
                                    });
                                }
                                shared_completed.fetch_add(1, Ordering::Relaxed);
                                continue;
                            }
                        }
                    }

                    if item.action == SyncActionKind::OverwriteModified {
                        let archive_rel = if encrypt_pass.is_some() {
                            format!("{}{}", item.relative_path, ENCRYPTED_EXT)
                        } else {
                            item.relative_path.clone()
                        };
                        if dst_root.join(&archive_rel).is_file() {
                            if let Some(snap_id) = &archive_snapshot_id {
                                match archive_existing_file(dst_root, &archive_rel, snap_id) {
                                    Ok(_) => {
                                        if let Ok(mut rep) = report_mutex.lock() {
                                            rep.archived_count += 1;
                                        }
                                    }
                                    Err(err) => {
                                        let msg = format!("Archive before overwrite failed: {err}");
                                        if let Ok(mut rep) = report_mutex.lock() {
                                            rep.failed_items.push(FailedItem {
                                                action: (*item).clone(),
                                                error: msg.clone(),
                                            });
                                            rep.action_logs.push(ActionLogItem {
                                                relative_path: item.relative_path.clone(),
                                                action: item.action,
                                                outcome: ActionLogOutcome::Failed,
                                                bytes: src_meta.len(),
                                                verified: false,
                                                verified_hash: None,
                                                error: Some(msg),
                                            });
                                        }
                                        shared_completed.fetch_add(1, Ordering::Relaxed);
                                        continue;
                                    }
                                }
                            }
                        }
                    }

                    let mut on_evt = |evt: CopyCallbackEvent| match evt {
                        CopyCallbackEvent::Chunk(chunk_bytes) => {
                            if let Some(pc) = pause_ctrl {
                                if pc.is_paused() {
                                    if let Ok(mut pm) = progress_mutex.lock() {
                                        (pm.0)(SyncProgressEvent {
                                            stage: SyncStage::Paused,
                                            current_file: item.relative_path.clone(),
                                            completed_files: shared_completed
                                                .load(Ordering::Relaxed),
                                            total_files,
                                            bytes_transferred: shared_bytes
                                                .load(Ordering::Relaxed),
                                            total_bytes: total_transfer_bytes,
                                            speed_bytes_per_sec: 0,
                                        });
                                        pm.1 = Instant::now();
                                    }
                                    if let Ok(dur) = pc.wait_if_paused(cancel_flag) {
                                        paused_ms_total
                                            .fetch_add(dur.as_millis() as u64, Ordering::Relaxed);
                                    }
                                }
                            }
                            if let Some(rl) = &rate_limiter {
                                rl.acquire(chunk_bytes, cancel_flag);
                            }
                            let cur_bytes =
                                shared_bytes.fetch_add(chunk_bytes, Ordering::Relaxed) + chunk_bytes;
                            let cur_session =
                                shared_session_bytes.fetch_add(chunk_bytes, Ordering::Relaxed)
                                    + chunk_bytes;
                            if let Ok(mut pm) = progress_mutex.try_lock() {
                                if pm.1.elapsed().as_millis() >= 60 {
                                    let active_ms = (start.elapsed().as_millis() as u64)
                                        .saturating_sub(paused_ms_total.load(Ordering::Relaxed));
                                    let elapsed_secs = (active_ms as f64 / 1000.0).max(0.001);
                                    let speed = (cur_session as f64 / elapsed_secs) as u64;
                                    (pm.0)(SyncProgressEvent {
                                        stage: SyncStage::Copying,
                                        current_file: item.relative_path.clone(),
                                        completed_files: shared_completed.load(Ordering::Relaxed),
                                        total_files,
                                        bytes_transferred: cur_bytes,
                                        total_bytes: total_transfer_bytes,
                                        speed_bytes_per_sec: speed,
                                    });
                                    pm.1 = Instant::now();
                                }
                            }
                        }
                        CopyCallbackEvent::ResumedOffset(offset_bytes) => {
                            // Already on disk — update progress bar without throttling or inflating speed
                            let cur_bytes = shared_bytes
                                .fetch_add(offset_bytes, Ordering::Relaxed)
                                + offset_bytes;
                            if let Ok(mut pm) = progress_mutex.try_lock() {
                                let elapsed_secs = start.elapsed().as_secs_f64().max(0.001);
                                let cur_session = shared_session_bytes.load(Ordering::Relaxed);
                                let speed = (cur_session as f64 / elapsed_secs) as u64;
                                (pm.0)(SyncProgressEvent {
                                    stage: SyncStage::Copying,
                                    current_file: item.relative_path.clone(),
                                    completed_files: shared_completed.load(Ordering::Relaxed),
                                    total_files,
                                    bytes_transferred: cur_bytes,
                                    total_bytes: total_transfer_bytes,
                                    speed_bytes_per_sec: speed,
                                });
                                pm.1 = Instant::now();
                            }
                        }
                        CopyCallbackEvent::Verifying => {
                            if let Ok(mut pm) = progress_mutex.try_lock() {
                                let elapsed_secs = start.elapsed().as_secs_f64().max(0.001);
                                let cur_session = shared_session_bytes.load(Ordering::Relaxed);
                                let speed = (cur_session as f64 / elapsed_secs) as u64;
                                (pm.0)(SyncProgressEvent {
                                    stage: SyncStage::Verifying,
                                    current_file: item.relative_path.clone(),
                                    completed_files: shared_completed.load(Ordering::Relaxed),
                                    total_files,
                                    bytes_transferred: shared_bytes.load(Ordering::Relaxed),
                                    total_bytes: total_transfer_bytes,
                                    speed_bytes_per_sec: speed,
                                });
                                pm.1 = Instant::now();
                            }
                        }
                    };

                    let copy_result = if let Some(pass) = encrypt_pass {
                        let enc_target = encrypted_dest_path(&dst_path);
                        encrypt_file_atomic(&src_path, &enc_target, pass, cancel_flag, &mut |n| {
                            on_evt(CopyCallbackEvent::Chunk(n))
                        })
                        .map(|bytes_total| CopyOutcome {
                            bytes_total,
                            resumed: false,
                            verified: false,
                            verified_hash: None,
                            encrypted: true,
                        })
                    } else if src_meta.len() >= resumable_threshold {
                        resumable_copy_large_file(
                            &src_path,
                            &dst_path,
                            resume_chunk_size,
                            request.verify_after_copy,
                            cancel_flag,
                            &mut on_evt,
                        )
                    } else {
                        atomic_copy_small_file(
                            &src_path,
                            &dst_path,
                            request.verify_after_copy,
                            cancel_flag,
                            &mut on_evt,
                        )
                    };

                    match copy_result {
                        Ok(outcome) => {
                            shared_consecutive_errors.store(0, Ordering::Relaxed);
                            if let Ok(mut rep) = report_mutex.lock() {
                                if outcome.resumed {
                                    rep.resumed_count += 1;
                                }
                                if outcome.verified {
                                    rep.verified_count += 1;
                                }
                                if outcome.encrypted {
                                    rep.encrypted_count += 1;
                                }
                                let log_outcome = match item.action {
                                    SyncActionKind::CopyNew => {
                                        rep.copied_count += 1;
                                        if outcome.resumed {
                                            ActionLogOutcome::Resumed
                                        } else {
                                            ActionLogOutcome::Copied
                                        }
                                    }
                                    SyncActionKind::OverwriteModified => {
                                        rep.updated_count += 1;
                                        if outcome.resumed {
                                            ActionLogOutcome::Resumed
                                        } else {
                                            ActionLogOutcome::Updated
                                        }
                                    }
                                    _ => ActionLogOutcome::Skipped,
                                };
                                rep.action_logs.push(ActionLogItem {
                                    relative_path: item.relative_path.clone(),
                                    action: item.action,
                                    outcome: log_outcome,
                                    bytes: outcome.bytes_total,
                                    verified: outcome.verified,
                                    verified_hash: outcome.verified_hash,
                                    error: None,
                                });
                            }
                        }
                        Err(CoreError::Cancelled) => {
                            if let Ok(mut rep) = report_mutex.lock() {
                                rep.cancelled = true;
                            }
                            break;
                        }
                        Err(err) => {
                            let fatal = matches!(&err, CoreError::Io(e) if is_fatal_device_error(e));
                            let errs =
                                shared_consecutive_errors.fetch_add(1, Ordering::Relaxed) + 1;
                            let msg = err.to_string();
                            if let Ok(mut rep) = report_mutex.lock() {
                                rep.failed_items.push(FailedItem {
                                    action: (*item).clone(),
                                    error: msg.clone(),
                                });
                                rep.action_logs.push(ActionLogItem {
                                    relative_path: item.relative_path.clone(),
                                    action: item.action,
                                    outcome: ActionLogOutcome::Failed,
                                    bytes: src_meta.len(),
                                    verified: false,
                                    verified_hash: None,
                                    error: Some(msg.clone()),
                                });
                                if fatal || errs >= CIRCUIT_BREAKER_THRESHOLD {
                                    shared_aborted.store(true, Ordering::SeqCst);
                                    rep.aborted_reason = Some(format!(
                                        "Sync aborted on device/I/O errors: {msg}"
                                    ));
                                }
                            }
                        }
                    }

                    shared_completed.fetch_add(1, Ordering::Relaxed);
                });
            }
        });

        report = report_mutex.into_inner().unwrap();
        if cancel_flag.load(Ordering::Relaxed) {
            report.cancelled = true;
        }
        completed_files = shared_completed.load(Ordering::Relaxed);
        bytes_transferred = shared_bytes.load(Ordering::Relaxed);
        session_bytes_transferred = shared_session_bytes.load(Ordering::Relaxed);
        consecutive_io_errors = shared_consecutive_errors.load(Ordering::Relaxed);
        last_emit = progress_mutex.into_inner().unwrap().1;
    } else {
    // Sequential path (default for HDDs, MTP, and single files)
    for item in &copies {
        if !check_pause(
            &mut on_progress,
            &item.relative_path,
            completed_files,
            bytes_transferred,
            session_bytes_transferred,
            &mut last_emit,
        ) || cancel_flag.load(Ordering::Relaxed)
        {
            report.cancelled = true;
            break;
        }
        if !dst_root.exists() {
            report.aborted_reason = Some(
                "Destination drive disconnected or mount point vanished during sync".to_string(),
            );
            break;
        }

        let src_path = src_root.join(&item.relative_path);
        let dst_path = dst_root.join(&item.relative_path);

        // Handle preserved symlinks when symlink_policy == SymlinkPolicy::Preserve
        if request.symlink_policy == SymlinkPolicy::Preserve {
            if let Ok(sym_meta) = fs::symlink_metadata(&src_path) {
                if sym_meta.file_type().is_symlink() {
                    match copy_preserved_symlink(&src_path, &dst_path) {
                        Ok(n) => {
                            consecutive_io_errors = 0;
                            match item.action {
                                SyncActionKind::CopyNew => report.copied_count += 1,
                                SyncActionKind::OverwriteModified => report.updated_count += 1,
                                _ => {}
                            }
                            report.action_logs.push(ActionLogItem {
                                relative_path: item.relative_path.clone(),
                                action: item.action,
                                outcome: if item.action == SyncActionKind::OverwriteModified {
                                    ActionLogOutcome::Updated
                                } else {
                                    ActionLogOutcome::Copied
                                },
                                bytes: n,
                                verified: false,
                                verified_hash: None,
                                error: None,
                            });
                        }
                        Err(err) => {
                            let msg = err.to_string();
                            report.failed_items.push(FailedItem {
                                action: (*item).clone(),
                                error: msg.clone(),
                            });
                            report.action_logs.push(ActionLogItem {
                                relative_path: item.relative_path.clone(),
                                action: item.action,
                                outcome: ActionLogOutcome::Failed,
                                bytes: 0,
                                verified: false,
                                verified_hash: None,
                                error: Some(msg),
                            });
                        }
                    }
                    completed_files += 1;
                    continue;
                }
            }
        }

        let src_meta = match fs::metadata(&src_path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                report.skipped_count += 1;
                completed_files += 1;
                continue;
            }
            Err(_) => {
                let err = "Source file disappeared after scan (skipped safely)".to_string();
                report.skipped_count += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: err.clone(),
                });
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Skipped,
                    bytes: 0,
                    verified: false,
                    verified_hash: None,
                    error: Some(err),
                });
                completed_files += 1;
                continue;
            }
        };

        if let Some(exp_size) = item.expected_src_size {
            if src_meta.len() != exp_size {
                let err = "Source file changed since last scan; please re-scan".to_string();
                report.skipped_count += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: err.clone(),
                });
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Skipped,
                    bytes: src_meta.len(),
                    verified: false,
                    verified_hash: None,
                    error: Some(err),
                });
                completed_files += 1;
                continue;
            }
        }
        if !source_is_mtp {
            if let Some(exp_mtime) = item.expected_src_mtime {
                let actual_mtime = src_meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                if (actual_mtime - exp_mtime).abs() > 2 {
                    let err = "Source file modified since last scan; please re-scan".to_string();
                    report.skipped_count += 1;
                    report.failed_items.push(FailedItem {
                        action: (*item).clone(),
                        error: err.clone(),
                    });
                    report.action_logs.push(ActionLogItem {
                        relative_path: item.relative_path.clone(),
                        action: item.action,
                        outcome: ActionLogOutcome::Skipped,
                        bytes: src_meta.len(),
                        verified: false,
                        verified_hash: None,
                        error: Some(err),
                    });
                    completed_files += 1;
                    continue;
                }
            }
        }

        // Phase 3: Archive existing destination file before overwriting Modified file
        if item.action == SyncActionKind::OverwriteModified {
            let archive_rel = if encrypt_pass.is_some() {
                format!("{}{}", item.relative_path, ENCRYPTED_EXT)
            } else {
                item.relative_path.clone()
            };
            if dst_root.join(&archive_rel).is_file() {
                if let Some(snap_id) = &archive_snapshot_id {
                    emit_progress(
                        &mut on_progress,
                        SyncStage::Archiving,
                        &item.relative_path,
                        completed_files,
                        bytes_transferred,
                        session_bytes_transferred,
                        false,
                        &mut last_emit,
                    );
                    match archive_existing_file(dst_root, &archive_rel, snap_id) {
                        Ok(_) => {
                            report.archived_count += 1;
                        }
                        Err(err) => {
                            let msg = format!("Archive before overwrite failed: {err}");
                            report.failed_items.push(FailedItem {
                                action: (*item).clone(),
                                error: msg.clone(),
                            });
                            report.action_logs.push(ActionLogItem {
                                relative_path: item.relative_path.clone(),
                                action: item.action,
                                outcome: ActionLogOutcome::Failed,
                                bytes: src_meta.len(),
                                verified: false,
                                verified_hash: None,
                                error: Some(msg),
                            });
                            completed_files += 1;
                            continue;
                        }
                    }
                }
            }
        }

        emit_progress(
            &mut on_progress,
            SyncStage::Copying,
            &item.relative_path,
            completed_files,
            bytes_transferred,
            session_bytes_transferred,
            false,
            &mut last_emit,
        );

        let use_resumable = !dest_is_mtp && src_meta.len() >= resumable_threshold;

        let mut handle_copy_event = |evt: CopyCallbackEvent| match evt {
            CopyCallbackEvent::Chunk(chunk_bytes) => {
                if !check_pause(
                    &mut on_progress,
                    &item.relative_path,
                    completed_files,
                    bytes_transferred,
                    session_bytes_transferred,
                    &mut last_emit,
                ) {
                    return;
                }
                if let Some(rl) = &rate_limiter {
                    rl.acquire(chunk_bytes, cancel_flag);
                }
                bytes_transferred = bytes_transferred.saturating_add(chunk_bytes);
                session_bytes_transferred = session_bytes_transferred.saturating_add(chunk_bytes);
                emit_progress(
                    &mut on_progress,
                    SyncStage::Copying,
                    &item.relative_path,
                    completed_files,
                    bytes_transferred,
                    session_bytes_transferred,
                    false,
                    &mut last_emit,
                );
            }
            CopyCallbackEvent::ResumedOffset(offset_bytes) => {
                // Already on disk — reflect progress without throttling or skewing live speed
                bytes_transferred = bytes_transferred.saturating_add(offset_bytes);
                emit_progress(
                    &mut on_progress,
                    SyncStage::Copying,
                    &item.relative_path,
                    completed_files,
                    bytes_transferred,
                    session_bytes_transferred,
                    true,
                    &mut last_emit,
                );
            }
            CopyCallbackEvent::Verifying => {
                emit_progress(
                    &mut on_progress,
                    SyncStage::Verifying,
                    &item.relative_path,
                    completed_files,
                    bytes_transferred,
                    session_bytes_transferred,
                    true,
                    &mut last_emit,
                );
            }
        };

        let copy_result = if let Some(pass) = encrypt_pass {
            let enc_target = encrypted_dest_path(&dst_path);
            encrypt_file_atomic(&src_path, &enc_target, pass, cancel_flag, &mut |n| {
                handle_copy_event(CopyCallbackEvent::Chunk(n))
            })
            .map(|bytes_total| CopyOutcome {
                bytes_total,
                resumed: false,
                verified: false,
                verified_hash: None,
                encrypted: true,
            })
        } else if use_resumable {
            resumable_copy_large_file(
                &src_path,
                &dst_path,
                resume_chunk_size,
                request.verify_after_copy,
                cancel_flag,
                &mut handle_copy_event,
            )
        } else {
            atomic_copy_small_file(
                &src_path,
                &dst_path,
                request.verify_after_copy,
                cancel_flag,
                &mut handle_copy_event,
            )
        };

        match copy_result {
            Ok(outcome) => {
                consecutive_io_errors = 0;
                if outcome.resumed {
                    report.resumed_count += 1;
                }
                if outcome.verified {
                    report.verified_count += 1;
                }
                if outcome.encrypted {
                    report.encrypted_count += 1;
                }
                let log_outcome = if outcome.resumed {
                    match item.action {
                        SyncActionKind::CopyNew => report.copied_count += 1,
                        SyncActionKind::OverwriteModified => report.updated_count += 1,
                        SyncActionKind::DeleteDestOnly | SyncActionKind::MoveRenamed => {}
                    }
                    ActionLogOutcome::Resumed
                } else {
                    match item.action {
                        SyncActionKind::CopyNew => {
                            report.copied_count += 1;
                            ActionLogOutcome::Copied
                        }
                        SyncActionKind::OverwriteModified => {
                            report.updated_count += 1;
                            ActionLogOutcome::Updated
                        }
                        SyncActionKind::DeleteDestOnly | SyncActionKind::MoveRenamed => {
                            ActionLogOutcome::Skipped
                        }
                    }
                };
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: log_outcome,
                    bytes: outcome.bytes_total,
                    verified: outcome.verified,
                    verified_hash: outcome.verified_hash,
                    error: None,
                });
            }
            Err(CoreError::Cancelled) => {
                report.cancelled = true;
                break;
            }
            Err(CoreError::Io(io_err)) => {
                let fatal = is_fatal_device_error(&io_err);
                let msg = io_err.to_string();
                consecutive_io_errors += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: msg.clone(),
                });
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Failed,
                    bytes: src_meta.len(),
                    verified: false,
                    verified_hash: None,
                    error: Some(msg.clone()),
                });
                if fatal || consecutive_io_errors >= CIRCUIT_BREAKER_THRESHOLD {
                    report.aborted_reason = Some(if fatal {
                        format!("Device I/O error aborted sync: {msg}")
                    } else {
                        format!(
                            "Sync aborted after {CIRCUIT_BREAKER_THRESHOLD} consecutive I/O failures (drive may be disconnected or read-only)"
                        )
                    });
                    break;
                }
            }
            Err(other_err) => {
                let msg = other_err.to_string();
                consecutive_io_errors += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: msg.clone(),
                });
                report.action_logs.push(ActionLogItem {
                    relative_path: item.relative_path.clone(),
                    action: item.action,
                    outcome: ActionLogOutcome::Failed,
                    bytes: src_meta.len(),
                    verified: false,
                    verified_hash: None,
                    error: Some(msg),
                });
                if consecutive_io_errors >= CIRCUIT_BREAKER_THRESHOLD {
                    report.aborted_reason = Some(format!(
                        "Sync aborted after {CIRCUIT_BREAKER_THRESHOLD} consecutive errors"
                    ));
                    break;
                }
            }
        }

        completed_files += 1;
    }
    }

    // Phase 3: Trash deletions
    if !report.cancelled && report.aborted_reason.is_none() && !trash_deletes.is_empty() {
        run_delete_batch(
            &trash_deletes,
            true,
            bytes_transferred,
            session_bytes_transferred,
            &mut report,
            &mut completed_files,
            &mut consecutive_io_errors,
            &mut on_progress,
            &mut last_emit,
        );
    }

    // Phase 3.4: Create requested empty directories when sync_empty_dirs is enabled
    if request.sync_empty_dirs
        && !report.cancelled
        && report.aborted_reason.is_none()
        && !request.empty_dirs.is_empty()
    {
        for rel_dir in &request.empty_dirs {
            if cancel_flag.load(Ordering::Relaxed) {
                report.cancelled = true;
                break;
            }
            let target_dir = dst_root.join(rel_dir);
            if !target_dir.exists() && fs::create_dir_all(&target_dir).is_ok() {
                report.empty_dirs_created += 1;
            }
        }
    }

    // Phase 3.5: Prune old BroSync Archive snapshots according to retention policy
    if report.archived_count > 0 && !report.cancelled && report.aborted_reason.is_none() {
        let policy = request.archive_retention.clone().unwrap_or_default();
        let _ = prune_archive(dst_root, &policy);
    }

    // Phase 4: Flush OS drive buffers before declaring completion
    if !report.cancelled
        && report.aborted_reason.is_none()
        && (report.copied_count > 0
            || report.updated_count > 0
            || report.deleted_count > 0
            || report.moved_count > 0
            || report.empty_dirs_created > 0)
    {
        emit_progress(
            &mut on_progress,
            SyncStage::Flushing,
            "Flushing OS buffers to drive...",
            completed_files,
            bytes_transferred,
            session_bytes_transferred,
            true,
            &mut last_emit,
        );
        flush_destination_fs(dst_root);
    }

    // Optional Post-Sync Hook (runs after drive flush when sync was not cancelled/aborted)
    if !report.cancelled && report.aborted_reason.is_none() {
        if let Some(post_cmd) = request.post_sync_hook.as_deref() {
            if let Err(err) = run_sync_hook(post_cmd, "Post-sync", src_root, dst_root, request.mode) {
                report.failed_items.push(FailedItem {
                    action: SyncActionItem {
                        relative_path: "<post-sync-hook>".to_string(),
                        action: SyncActionKind::CopyNew,
                        expected_src_size: None,
                        expected_src_mtime: None,
                        move_from_path: None,
                    },
                    error: err.to_string(),
                });
            }
        }
    }

    report.bytes_transferred = bytes_transferred;
    report.duration_ms = start.elapsed().as_millis() as u64;

    emit_progress(
        &mut on_progress,
        SyncStage::Flushing,
        "",
        completed_files,
        bytes_transferred,
        session_bytes_transferred,
        true,
        &mut last_emit,
    );

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::differ::scan_and_diff;
    use crate::models::{CompareMethod, DiffStatus, ScanRequest};
    use tempfile::tempdir;

    fn base_sync_request(
        scan_id: String,
        src: &Path,
        dst: &Path,
        mode: SyncMode,
        use_trash: bool,
        verify_after_copy: bool,
        actions: Vec<SyncActionItem>,
    ) -> SyncRequest {
        SyncRequest {
            scan_id,
            source: src.to_string_lossy().into_owned(),
            destination: dst.to_string_lossy().into_owned(),
            mode,
            use_trash,
            verify_after_copy,
            archive_before_overwrite: false,
            archive_retention: None,
            max_bytes_per_sec: None,
            parallel_workers: None,
            encrypt_passphrase: None,
            profile_id: None,
            profile_name: None,
            compare_method: Some(CompareMethod::FastMetadata),
            sync_empty_dirs: false,
            empty_dirs: Vec::new(),
            symlink_policy: SymlinkPolicy::Skip,
            pre_sync_hook: None,
            post_sync_hook: None,
            actions,
        }
    }

    #[test]
    fn safe_copy_copies_selected_and_preserves_orphans() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::create_dir_all(src.path().join("docs")).unwrap();
        fs::write(src.path().join("docs/a.txt"), b"alpha").unwrap();
        fs::write(src.path().join("docs/b.txt"), b"beta").unwrap();
        fs::write(dst.path().join("orphan.txt"), b"keep me").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::SafeCopy,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: false,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        let actions: Vec<SyncActionItem> = scan
            .entries
            .iter()
            .filter(|e| e.relative_path == "docs/a.txt")
            .map(|e| SyncActionItem {
                relative_path: e.relative_path.clone(),
                action: SyncActionKind::CopyNew,
                expected_src_size: e.src_size,
                expected_src_mtime: e.src_mtime,
                move_from_path: None,
            })
            .collect();

        let report = execute_sync(
            &base_sync_request(
                scan.scan_id,
                src.path(),
                dst.path(),
                SyncMode::SafeCopy,
                true,
                false,
                actions,
            ),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.copied_count, 1);
        assert_eq!(report.deleted_count, 0);
        assert_eq!(fs::read(dst.path().join("docs/a.txt")).unwrap(), b"alpha");
        assert!(!dst.path().join("docs/b.txt").exists());
        assert!(dst.path().join("orphan.txt").exists());
    }

    #[test]
    fn mirror_permanent_delete_removes_orphans_and_empty_dirs() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::create_dir_all(dst.path().join("old_dir/nested")).unwrap();
        fs::write(dst.path().join("old_dir/nested/junk.txt"), b"bye").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: false,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        let actions: Vec<SyncActionItem> = scan
            .entries
            .iter()
            .filter(|e| e.status == DiffStatus::DestinationOnly)
            .map(|e| SyncActionItem {
                relative_path: e.relative_path.clone(),
                action: SyncActionKind::DeleteDestOnly,
                expected_src_size: None,
                expected_src_mtime: None,
                move_from_path: None,
            })
            .collect();

        let report = execute_sync(
            &base_sync_request(
                scan.scan_id,
                src.path(),
                dst.path(),
                SyncMode::Mirror,
                false,
                false,
                actions,
            ),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.deleted_count, 1);
        assert!(!dst.path().join("old_dir/nested/junk.txt").exists());
        assert!(!dst.path().join("old_dir").exists());
    }

    #[test]
    fn stale_diff_protection_never_deletes_when_source_disappears() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::write(src.path().join("doc.txt"), b"new version").unwrap();
        fs::write(dst.path().join("doc.txt"), b"old").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: false,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        fs::remove_file(src.path().join("doc.txt")).unwrap();

        let entry = &scan.entries[0];
        let report = execute_sync(
            &base_sync_request(
                scan.scan_id,
                src.path(),
                dst.path(),
                SyncMode::Mirror,
                false,
                false,
                vec![SyncActionItem {
                    relative_path: entry.relative_path.clone(),
                    action: SyncActionKind::OverwriteModified,
                    expected_src_size: entry.src_size,
                    expected_src_mtime: entry.src_mtime,
                    move_from_path: None,
                }],
            ),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert!(dst.path().join("doc.txt").exists());
        assert_eq!(fs::read(dst.path().join("doc.txt")).unwrap(), b"old");
        assert_eq!(report.deleted_count, 0);
        assert_eq!(report.skipped_count, 1);
    }

    #[test]
    fn atomic_copy_cleans_up_tmp_file_when_cancelled() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let src_file = src.path().join("big.bin");
        fs::write(&src_file, vec![42u8; 512 * 1024]).unwrap();

        let cancel = AtomicBool::new(true);
        let res = atomic_copy_small_file(
            &src_file,
            &dst.path().join("big.bin"),
            false,
            &cancel,
            &mut |_| {},
        );
        assert!(matches!(res, Err(CoreError::Cancelled)));
        assert!(!dst.path().join(".brosync.big.bin.tmp").exists());
        assert!(!dst.path().join("big.bin").exists());
    }

    #[test]
    fn verify_after_copy_confirms_blake3_integrity() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        fs::write(src.path().join("verified.dat"), b"integrity check payload").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::SafeCopy,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: false,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        let e = &scan.entries[0];
        let report = execute_sync(
            &base_sync_request(
                scan.scan_id,
                src.path(),
                dst.path(),
                SyncMode::SafeCopy,
                true,
                true,
                vec![SyncActionItem {
                    relative_path: e.relative_path.clone(),
                    action: SyncActionKind::CopyNew,
                    expected_src_size: e.src_size,
                    expected_src_mtime: e.src_mtime,
                    move_from_path: None,
                }],
            ),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.copied_count, 1);
        assert_eq!(report.verified_count, 1);
        assert!(report.action_logs[0].verified);
    }

    #[test]
    fn resumable_copy_resumes_from_verified_chunk_and_cleans_sidecar() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        // Create a 200 KB deterministic file; use 64 KB threshold & 64 KB chunk size
        let payload: Vec<u8> = (0..(200 * 1024)).map(|i| (i % 251) as u8).collect();
        let src_file = src.path().join("movie.mkv");
        let dst_file = dst.path().join("movie.mkv");
        fs::write(&src_file, &payload).unwrap();

        // First attempt: cancel right after >= 128 KB (2 completed 64 KB chunks)
        let cancel = AtomicBool::new(false);
        let mut seen_bytes = 0u64;
        let first_res = resumable_copy_large_file(
            &src_file,
            &dst_file,
            64 * 1024,
            true,
            &cancel,
            &mut |evt| {
                if let CopyCallbackEvent::Chunk(n) = evt {
                    seen_bytes += n;
                    if seen_bytes >= 128 * 1024 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
            },
        );
        assert!(matches!(first_res, Err(CoreError::Cancelled)));
        assert!(part_file_path(&dst_file).exists());
        assert!(resume_sidecar_path(&dst_file).exists());

        // Second attempt: resume cleanly and verify full BLAKE3 match
        let cancel2 = AtomicBool::new(false);
        let outcome = resumable_copy_large_file(
            &src_file,
            &dst_file,
            64 * 1024,
            true,
            &cancel2,
            &mut |_| {},
        )
        .unwrap();

        assert!(outcome.resumed);
        assert!(outcome.verified);
        assert_eq!(fs::read(&dst_file).unwrap(), payload);
        assert!(!part_file_path(&dst_file).exists());
        assert!(!resume_sidecar_path(&dst_file).exists());
    }

    #[test]
    fn resumable_copy_restarts_if_part_file_chunk_corrupted() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let payload: Vec<u8> = (0..(150 * 1024)).map(|i| (i % 199) as u8).collect();
        let src_file = src.path().join("archive.tar");
        let dst_file = dst.path().join("archive.tar");
        fs::write(&src_file, &payload).unwrap();

        let cancel = AtomicBool::new(false);
        let mut seen = 0u64;
        let _ = resumable_copy_large_file(
            &src_file,
            &dst_file,
            64 * 1024,
            false,
            &cancel,
            &mut |evt| {
                if let CopyCallbackEvent::Chunk(n) = evt {
                    seen += n;
                    if seen >= 64 * 1024 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
            },
        );

        // Corrupt a byte inside the first 64 KB chunk of .part
        let part = part_file_path(&dst_file);
        let mut bytes = fs::read(&part).unwrap();
        bytes[100] ^= 0xFF;
        fs::write(&part, bytes).unwrap();

        let cancel2 = AtomicBool::new(false);
        let outcome = resumable_copy_large_file(
            &src_file,
            &dst_file,
            64 * 1024,
            true,
            &cancel2,
            &mut |_| {},
        )
        .unwrap();

        // Must have detected corruption and restarted from 0 (resumed == false)
        assert!(!outcome.resumed);
        assert!(outcome.verified);
        assert_eq!(fs::read(&dst_file).unwrap(), payload);
    }

    #[test]
    fn blocks_protected_root_in_mirror_mode() {
        assert!(is_protected_mirror_root(Path::new("/")));
    }

    #[test]
    fn executes_move_renamed_instantly_and_prunes_old_dir() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::create_dir_all(src.path().join("Archive")).unwrap();
        fs::write(src.path().join("Archive/video.mp4"), b"video-data-123456").unwrap();

        fs::create_dir_all(dst.path().join("OldFolder")).unwrap();
        fs::write(dst.path().join("OldFolder/video.mp4"), b"video-data-123456").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: true,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(scan.summary.moved_count, 1);
        let moved = &scan.entries[0];
        let report = execute_sync(
            &base_sync_request(
                scan.scan_id,
                src.path(),
                dst.path(),
                SyncMode::Mirror,
                true,
                false,
                vec![SyncActionItem {
                    relative_path: moved.relative_path.clone(),
                    action: SyncActionKind::MoveRenamed,
                    expected_src_size: moved.src_size,
                    expected_src_mtime: moved.src_mtime,
                    move_from_path: moved.moved_from.clone(),
                }],
            ),
            &cancel,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.moved_count, 1);
        assert_eq!(report.copied_count, 0);
        assert!(dst.path().join("Archive/video.mp4").exists());
        assert!(!dst.path().join("OldFolder").exists());
    }

    #[test]
    fn archives_modified_and_deleted_files_before_overwrite() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::write(src.path().join("report.txt"), b"v2-longer-report").unwrap();
        fs::write(dst.path().join("report.txt"), b"v1").unwrap();
        fs::write(dst.path().join("removed.txt"), b"deleted-old").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: false,
                encrypted_mode: false,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        let actions: Vec<SyncActionItem> = scan
            .entries
            .iter()
            .map(|e| SyncActionItem {
                relative_path: e.relative_path.clone(),
                action: match e.status {
                    DiffStatus::Modified => SyncActionKind::OverwriteModified,
                    DiffStatus::DestinationOnly => SyncActionKind::DeleteDestOnly,
                    _ => SyncActionKind::CopyNew,
                },
                expected_src_size: e.src_size,
                expected_src_mtime: e.src_mtime,
                move_from_path: None,
            })
            .collect();

        let mut req = base_sync_request(
            scan.scan_id,
            src.path(),
            dst.path(),
            SyncMode::Mirror,
            false,
            false,
            actions,
        );
        req.archive_before_overwrite = true;

        let report = execute_sync(&req, &cancel, |_| {}).unwrap();
        assert_eq!(report.updated_count, 1);
        assert_eq!(report.deleted_count, 1);
        assert_eq!(report.archived_count, 2);
        assert_eq!(
            fs::read(dst.path().join("report.txt")).unwrap(),
            b"v2-longer-report"
        );
        assert!(!dst.path().join("removed.txt").exists());

        let archived = crate::versioning::list_archived_versions(dst.path()).unwrap();
        assert_eq!(archived.len(), 2);
    }

    #[test]
    fn encrypted_sync_creates_vault_files_and_decrypts_back() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let restore_dir = tempdir().unwrap();

        fs::write(src.path().join("keys.txt"), b"top-secret-key-material").unwrap();

        let cancel = AtomicBool::new(false);
        let mut req = base_sync_request(
            "enc-1".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            vec![SyncActionItem {
                relative_path: "keys.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: Some(23),
                expected_src_mtime: None,
                move_from_path: None,
            }],
        );
        req.encrypt_passphrase = Some("vault-pass-2026".to_string());

        let report = execute_sync(&req, &cancel, |_| {}).unwrap();
        assert_eq!(report.copied_count, 1);
        assert_eq!(report.encrypted_count, 1);

        let enc_file = dst.path().join("keys.txt.brosync.enc");
        assert!(enc_file.exists());
        assert!(!dst.path().join("keys.txt").exists());
        assert_ne!(fs::read(&enc_file).unwrap(), b"top-secret-key-material");

        let restored_n =
            crate::crypto::decrypt_path(dst.path(), restore_dir.path(), "vault-pass-2026").unwrap();
        assert_eq!(restored_n, 1);
        assert_eq!(
            fs::read(restore_dir.path().join("keys.txt")).unwrap(),
            b"top-secret-key-material"
        );
    }

    #[test]
    fn parallel_ssd_workers_copy_multiple_files_safely() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let mut actions = Vec::new();
        for i in 0..12 {
            let name = format!("item_{i}.txt");
            fs::write(src.path().join(&name), format!("payload-{i}")).unwrap();
            actions.push(SyncActionItem {
                relative_path: name,
                action: SyncActionKind::CopyNew,
                expected_src_size: None,
                expected_src_mtime: None,
                move_from_path: None,
            });
        }

        let cancel = AtomicBool::new(false);
        let mut req = base_sync_request(
            "par-1".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            true,
            actions,
        );
        req.parallel_workers = Some(3);

        let report = execute_sync(&req, &cancel, |_| {}).unwrap();
        assert_eq!(report.copied_count, 12);
        assert_eq!(report.verified_count, 12);
        assert!(report.failed_items.is_empty());
        assert_eq!(fs::read_to_string(dst.path().join("item_7.txt")).unwrap(), "payload-7");
    }

    #[test]
    fn resumable_copy_with_bandwidth_throttle_does_not_deadlock() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        // 768 KB file with 256 KB resume chunks and tight 1 MB/s throttle (burst = 256 KB < 512 KB resumed offset)
        let payload: Vec<u8> = (0..(768 * 1024)).map(|i| (i % 241) as u8).collect();
        let src_file = src.path().join("large.bin");
        let dst_file = dst.path().join("large.bin");
        fs::write(&src_file, &payload).unwrap();

        // First attempt: cancel deterministically right after 512 KB (2 completed 256 KB chunks)
        let cancel1 = AtomicBool::new(false);
        let mut seen_bytes = 0u64;
        let first_res = resumable_copy_large_file(
            &src_file,
            &dst_file,
            256 * 1024,
            false,
            &cancel1,
            &mut |evt| {
                if let CopyCallbackEvent::Chunk(n) = evt {
                    seen_bytes += n;
                    if seen_bytes >= 512 * 1024 {
                        cancel1.store(true, Ordering::Relaxed);
                    }
                }
            },
        );
        assert!(matches!(first_res, Err(CoreError::Cancelled)));
        assert!(part_file_path(&dst_file).exists());
        assert!(resume_sidecar_path(&dst_file).exists());

        // Second run via execute_sync_with_options with tight 1 MB/s throttle (burst 256 KB < resumed 512 KB)
        let action = SyncActionItem {
            relative_path: "large.bin".to_string(),
            action: SyncActionKind::CopyNew,
            expected_src_size: Some(payload.len() as u64),
            expected_src_mtime: None,
            move_from_path: None,
        };
        let cancel2 = AtomicBool::new(false);
        let mut req2 = base_sync_request(
            "res-2".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            true,
            vec![action],
        );
        req2.max_bytes_per_sec = Some(1024 * 1024);

        let r2 =
            execute_sync_with_options(&req2, 128 * 1024, 256 * 1024, &cancel2, None, |_| {}).unwrap();
        assert!(!r2.cancelled);
        assert_eq!(r2.resumed_count, 1);
        assert_eq!(r2.verified_count, 1);
        assert_eq!(fs::read(&dst_file).unwrap(), payload);
    }

    #[test]
    fn parallel_workers_enforce_stale_diff_and_set_cancelled_flag() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::write(src.path().join("a.txt"), b"initial").unwrap();
        fs::write(src.path().join("b.txt"), b"ok-file").unwrap();

        // Simulate stale diff: a.txt changed size after scan
        let actions = vec![
            SyncActionItem {
                relative_path: "a.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: Some(999), // mismatched!
                expected_src_mtime: None,
                move_from_path: None,
            },
            SyncActionItem {
                relative_path: "b.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: Some(7),
                expected_src_mtime: None,
                move_from_path: None,
            },
        ];

        let cancel = AtomicBool::new(false);
        let mut req = base_sync_request(
            "par-stale".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            actions,
        );
        req.parallel_workers = Some(2);

        let report = execute_sync(&req, &cancel, |_| {}).unwrap();
        assert_eq!(report.copied_count, 1);
        assert_eq!(report.skipped_count, 1);
        assert!(!dst.path().join("a.txt").exists());
        assert!(dst.path().join("b.txt").exists());

        // Pre-cancelled parallel run must report cancelled == true
        let pre_cancel = AtomicBool::new(true);
        let report_c = execute_sync(&req, &pre_cancel, |_| {}).unwrap();
        assert!(report_c.cancelled);
    }

    #[test]
    fn vault_canary_rejects_mismatched_passphrase_before_copying() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        fs::write(src.path().join("first.txt"), b"secret-one").unwrap();
        let cancel = AtomicBool::new(false);
        let mut req1 = base_sync_request(
            "v1".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            vec![SyncActionItem {
                relative_path: "first.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: None,
                expected_src_mtime: None,
                move_from_path: None,
            }],
        );
        req1.encrypt_passphrase = Some("correct-pass".to_string());
        execute_sync(&req1, &cancel, |_| {}).unwrap();
        assert!(dst.path().join(crate::crypto::VAULT_CANARY_FILENAME).is_file());

        // Second sync with wrong passphrase must fail BEFORE writing second.txt
        fs::write(src.path().join("second.txt"), b"secret-two").unwrap();
        let mut req2 = base_sync_request(
            "v2".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            vec![SyncActionItem {
                relative_path: "second.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: None,
                expected_src_mtime: None,
                move_from_path: None,
            }],
        );
        req2.encrypt_passphrase = Some("wrong-pass".to_string());
        let err = execute_sync(&req2, &cancel, |_| {}).unwrap_err();
        assert!(err.to_string().contains("passphrase mismatch"));
        assert!(!dst.path().join("second.txt.brosync.enc").exists());
    }

    #[test]
    fn pause_controller_pauses_and_resumes_sync_cleanly() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        fs::write(src.path().join("a.txt"), b"hello-pause").unwrap();

        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let pauser = std::sync::Arc::new(PauseController::new());
        pauser.pause();

        let pauser_wake = std::sync::Arc::clone(&pauser);
        let wake_thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(90));
            pauser_wake.resume();
        });

        let req = base_sync_request(
            "p1".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            vec![SyncActionItem {
                relative_path: "a.txt".to_string(),
                action: SyncActionKind::CopyNew,
                expected_src_size: None,
                expected_src_mtime: None,
                move_from_path: None,
            }],
        );
        let mut saw_paused_stage = false;
        let report = execute_sync_controlled(&req, &cancel, Some(&pauser), |evt| {
            if evt.stage == SyncStage::Paused {
                saw_paused_stage = true;
            }
        })
        .unwrap();
        wake_thread.join().unwrap();

        assert!(saw_paused_stage);
        assert_eq!(report.copied_count, 1);
        assert_eq!(fs::read(dst.path().join("a.txt")).unwrap(), b"hello-pause");
    }

    #[test]
    fn syncs_empty_directories_and_runs_hooks() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        fs::create_dir_all(src.path().join("empty_a/nested_empty")).unwrap();

        let marker = dst.path().join("hook_ran.txt");
        let cancel = AtomicBool::new(false);
        let mut req = base_sync_request(
            "ed1".to_string(),
            src.path(),
            dst.path(),
            SyncMode::SafeCopy,
            true,
            false,
            vec![],
        );
        req.sync_empty_dirs = true;
        req.empty_dirs = vec!["empty_a/nested_empty".to_string()];
        req.post_sync_hook = Some(format!("echo ok > '{}'", marker.display()));

        let report = execute_sync(&req, &cancel, |_| {}).unwrap();
        assert_eq!(report.empty_dirs_created, 1);
        assert!(dst.path().join("empty_a/nested_empty").is_dir());
        assert!(marker.is_file());
    }
}
