use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use filetime::{set_file_mtime, FileTime};

use crate::differ::validate_source_dest_paths;
use crate::drives::{get_disk_space, is_mtp_path};
use crate::models::{
    CoreError, FailedItem, SyncActionItem, SyncActionKind, SyncMode, SyncProgressEvent,
    SyncReport, SyncRequest, SyncStage,
};

const COPY_BUF_SIZE: usize = 256 * 1024; // 256 KB sequential streaming buffer
const CIRCUIT_BREAKER_THRESHOLD: usize = 5;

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

fn temp_file_path(dest_file: &Path) -> PathBuf {
    let file_name = dest_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp_name = format!(".brosync.{file_name}.tmp");
    dest_file.with_file_name(tmp_name)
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
    if is_mtp_path(dest_root) {
        return;
    }
    if let Ok(dir_file) = File::open(dest_root) {
        unsafe {
            libc::syncfs(dir_file.as_raw_fd());
        }
    }
}

fn compute_required_free_bytes(
    src_root: &Path,
    dst_root: &Path,
    copy_actions: &[&SyncActionItem],
    perm_delete_actions: &[&SyncActionItem],
) -> (u64, u64) {
    let mut total_transfer: u64 = 0;
    let mut net_delta: i128 = 0;
    let mut max_overwrite_size: u64 = 0;

    // Permanent deletions run before copies and reclaim space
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
                let dst_sz = fs::metadata(dst_root.join(&item.relative_path))
                    .map(|m| m.len())
                    .unwrap_or(0);
                net_delta += (src_sz as i128) - (dst_sz as i128);
                if src_sz > max_overwrite_size {
                    max_overwrite_size = src_sz;
                }
            }
            SyncActionKind::DeleteDestOnly => {}
        }
    }

    let positive_delta = if net_delta > 0 { net_delta as u64 } else { 0 };
    let required = positive_delta.saturating_add(max_overwrite_size);
    (total_transfer, required)
}

fn atomic_copy_file<F>(
    src_path: &Path,
    dst_path: &Path,
    cancel_flag: &AtomicBool,
    on_chunk: &mut F,
) -> Result<u64, CoreError>
where
    F: FnMut(u64),
{
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let src_meta = fs::metadata(src_path)?;
    let src_mtime = src_meta.modified().ok().map(FileTime::from_system_time);

    let mut reader = File::open(src_path)?;
    let tmp_path = temp_file_path(dst_path);

    let copy_res: Result<u64, CoreError> = (|| {
        let mut writer = File::create(&tmp_path)?;
        let mut buf = vec![0u8; COPY_BUF_SIZE];
        let mut written_total: u64 = 0;

        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            written_total = written_total.saturating_add(n as u64);
            on_chunk(n as u64);
        }

        // Flush OS buffers for this file before atomic rename
        let _ = writer.sync_data();
        drop(writer);

        if let Some(mtime) = src_mtime {
            let _ = set_file_mtime(&tmp_path, mtime);
        }

        fs::rename(&tmp_path, dst_path)?;
        Ok(written_total)
    })();

    if copy_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    copy_res
}

pub fn execute_sync<F>(
    request: &SyncRequest,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> Result<SyncReport, CoreError>
where
    F: FnMut(SyncProgressEvent),
{
    let start = Instant::now();
    let src_root = Path::new(&request.source);
    let dst_root = Path::new(&request.destination);

    validate_source_dest_paths(src_root, dst_root)?;
    let canon_dst = fs::canonicalize(dst_root)?;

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

    // Separate actions by phase:
    // 1. Permanent deletions (Mirror + !use_trash) run BEFORE copies to reclaim disk space
    // 2. Copies (CopyNew & OverwriteModified)
    // 3. Trash deletions (Mirror + use_trash) run AFTER copies (Trash doesn't free disk space anyway)
    let mut perm_deletes: Vec<&SyncActionItem> = Vec::new();
    let mut trash_deletes: Vec<&SyncActionItem> = Vec::new();
    let mut copies: Vec<&SyncActionItem> = Vec::new();

    for item in &request.actions {
        match item.action {
            SyncActionKind::CopyNew | SyncActionKind::OverwriteModified => copies.push(item),
            SyncActionKind::DeleteDestOnly => {
                if request.mode == SyncMode::Mirror {
                    if request.use_trash {
                        trash_deletes.push(item);
                    } else {
                        perm_deletes.push(item);
                    }
                }
            }
        }
    }

    let (total_transfer_bytes, required_free_bytes) =
        compute_required_free_bytes(src_root, dst_root, &copies, &perm_deletes);

    // Pre-flight disk space verification (skip strict block only if target reports 0 total_bytes, e.g. MTP)
    if let Ok(space) = get_disk_space(dst_root) {
        if space.total_bytes > 0 && required_free_bytes > space.free_bytes {
            return Err(CoreError::InsufficientSpace {
                needed: required_free_bytes,
                available: space.free_bytes,
            });
        }
    }

    let total_files = perm_deletes.len() + copies.len() + trash_deletes.len();
    let mut report = SyncReport::default();
    let mut completed_files: usize = 0;
    let mut bytes_transferred: u64 = 0;
    let mut consecutive_io_errors: usize = 0;
    let mut last_emit = Instant::now();

    let emit_progress = |on_progress: &mut F,
                         stage: SyncStage,
                         current_file: &str,
                         completed: usize,
                         bytes: u64,
                         force: bool,
                         last_emit: &mut Instant| {
        if force || last_emit.elapsed().as_millis() >= 60 {
            let elapsed_secs = start.elapsed().as_secs_f64().max(0.001);
            let speed = (bytes as f64 / elapsed_secs) as u64;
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

    // Helper closure for deleting destination-only items
    let run_delete_batch = |batch: &[&SyncActionItem],
                            use_trash: bool,
                            current_bytes_transferred: u64,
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

            // Stale-diff protection: if file appeared in Source since scan, do NOT delete it!
            let src_path = src_root.join(&item.relative_path);
            if src_path.exists() {
                report.skipped_count += 1;
                *completed_files += 1;
                continue;
            }

            let dst_path = dst_root.join(&item.relative_path);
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
                false,
                last_emit,
            );

            let del_res: Result<(), (String, bool)> = if use_trash {
                trash::delete(&dst_path).map_err(|e| {
                    (
                        format!("Trash failed (permanent delete was NOT performed): {e}"),
                        false,
                    )
                })
            } else {
                fs::remove_file(&dst_path).map_err(|e| (e.to_string(), is_fatal_device_error(&e)))
            };

            match del_res {
                Ok(()) => {
                    *consecutive_io_errors = 0;
                    report.deleted_count += 1;
                    prune_empty_parents(dst_path.parent(), dst_root);
                }
                Err((err_msg, fatal)) => {
                    *consecutive_io_errors += 1;
                    report.failed_items.push(FailedItem {
                        action: (*item).clone(),
                        error: err_msg.clone(),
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

    // Phase 1: Permanent deletions (if opted-in)
    if !perm_deletes.is_empty()
        && !run_delete_batch(
            &perm_deletes,
            false,
            bytes_transferred,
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

    // Phase 2: Sequential atomic copies
    for item in &copies {
        if cancel_flag.load(Ordering::Relaxed) {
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

        // Stale-diff protection: verify source still exists and matches expected metadata
        let src_meta = match fs::metadata(&src_path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                report.skipped_count += 1;
                completed_files += 1;
                continue;
            }
            Err(_) => {
                // Source vanished between scan and execute -> skip safely (never delete destination!)
                report.skipped_count += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: "Source file disappeared after scan (skipped safely)".to_string(),
                });
                completed_files += 1;
                continue;
            }
        };

        if let Some(exp_size) = item.expected_src_size {
            if src_meta.len() != exp_size {
                report.skipped_count += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: "Source file changed since last scan; please re-scan".to_string(),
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
                    report.skipped_count += 1;
                    report.failed_items.push(FailedItem {
                        action: (*item).clone(),
                        error: "Source file modified since last scan; please re-scan".to_string(),
                    });
                    completed_files += 1;
                    continue;
                }
            }
        }

        emit_progress(
            &mut on_progress,
            SyncStage::Copying,
            &item.relative_path,
            completed_files,
            bytes_transferred,
            false,
            &mut last_emit,
        );

        let copy_result = atomic_copy_file(&src_path, &dst_path, cancel_flag, &mut |chunk_bytes| {
            bytes_transferred = bytes_transferred.saturating_add(chunk_bytes);
            emit_progress(
                &mut on_progress,
                SyncStage::Copying,
                &item.relative_path,
                completed_files,
                bytes_transferred,
                false,
                &mut last_emit,
            );
        });

        match copy_result {
            Ok(_) => {
                consecutive_io_errors = 0;
                match item.action {
                    SyncActionKind::CopyNew => report.copied_count += 1,
                    SyncActionKind::OverwriteModified => report.updated_count += 1,
                    SyncActionKind::DeleteDestOnly => {}
                }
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
                consecutive_io_errors += 1;
                report.failed_items.push(FailedItem {
                    action: (*item).clone(),
                    error: other_err.to_string(),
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

    // Phase 3: Trash deletions (if not cancelled/aborted)
    if !report.cancelled && report.aborted_reason.is_none() && !trash_deletes.is_empty() {
        run_delete_batch(
            &trash_deletes,
            true,
            bytes_transferred,
            &mut report,
            &mut completed_files,
            &mut consecutive_io_errors,
            &mut on_progress,
            &mut last_emit,
        );
    }

    // Phase 4: Flush OS drive buffers before declaring completion
    if !report.cancelled
        && report.aborted_reason.is_none()
        && (report.copied_count > 0 || report.updated_count > 0 || report.deleted_count > 0)
    {
        emit_progress(
            &mut on_progress,
            SyncStage::Flushing,
            "Flushing OS buffers to drive...",
            completed_files,
            bytes_transferred,
            true,
            &mut last_emit,
        );
        flush_destination_fs(dst_root);
    }

    report.bytes_transferred = bytes_transferred;
    report.duration_ms = start.elapsed().as_millis() as u64;

    emit_progress(
        &mut on_progress,
        SyncStage::Flushing,
        "",
        completed_files,
        bytes_transferred,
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
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // Select only docs/a.txt (leave docs/b.txt unchecked)
        let actions: Vec<SyncActionItem> = scan
            .entries
            .iter()
            .filter(|e| e.relative_path == "docs/a.txt")
            .map(|e| SyncActionItem {
                relative_path: e.relative_path.clone(),
                action: SyncActionKind::CopyNew,
                expected_src_size: e.src_size,
                expected_src_mtime: e.src_mtime,
            })
            .collect();

        let report = execute_sync(
            &SyncRequest {
                scan_id: scan.scan_id,
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::SafeCopy,
                use_trash: true,
                actions,
            },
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
            })
            .collect();

        let report = execute_sync(
            &SyncRequest {
                scan_id: scan.scan_id,
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                use_trash: false,
                actions,
            },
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
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // Simulate source file vanishing between scan and execute!
        fs::remove_file(src.path().join("doc.txt")).unwrap();

        let entry = &scan.entries[0];
        let report = execute_sync(
            &SyncRequest {
                scan_id: scan.scan_id,
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                use_trash: false,
                actions: vec![SyncActionItem {
                    relative_path: entry.relative_path.clone(),
                    action: SyncActionKind::OverwriteModified,
                    expected_src_size: entry.src_size,
                    expected_src_mtime: entry.src_mtime,
                }],
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // Destination file MUST still exist and not be deleted!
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
        let res = atomic_copy_file(&src_file, &dst.path().join("big.bin"), &cancel, &mut |_| {});
        assert!(matches!(res, Err(CoreError::Cancelled)));
        assert!(!dst.path().join(".brosync.big.bin.tmp").exists());
        assert!(!dst.path().join("big.bin").exists());
    }

    #[test]
    fn blocks_protected_root_in_mirror_mode() {
        assert!(is_protected_mirror_root(Path::new("/")));
    }
}
