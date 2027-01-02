use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::crypto::{read_vault_header, strip_encrypted_ext};
use crate::drives::{get_disk_space, is_mtp_path, is_network_path};
use crate::ignore::IgnoreMatcher;
use crate::models::{
    CompareMethod, CoreError, DiffEntry, DiffStatus, DiffSummary, ScanPhase, ScanProgressEvent,
    ScanRequest, ScanResult, ScanWarning, SyncMode, WarningKind,
};
use crate::rename::detect_moves_and_renames;
use crate::scanner::{scan_directory_with_options, ScanOptions};

const FAT32_MAX_FILE_SIZE: u64 = 4_294_967_295; // 4 GiB - 1 byte
const MTIME_TOLERANCE_SECS: i64 = 2;
const HASH_BUF_SIZE: usize = 64 * 1024;

static SCAN_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_scan_id() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = SCAN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("scan-{ts}-{seq}")
}

pub fn validate_source_dest_paths(source: &Path, destination: &Path) -> Result<(), CoreError> {
    if !source.exists() {
        return Err(CoreError::PathNotFound(source.display().to_string()));
    }
    if !source.is_dir() {
        return Err(CoreError::NotADirectory(source.display().to_string()));
    }
    if !destination.exists() {
        return Err(CoreError::PathNotFound(destination.display().to_string()));
    }
    if !destination.is_dir() {
        return Err(CoreError::NotADirectory(destination.display().to_string()));
    }

    let canon_src = fs::canonicalize(source)?;
    let canon_dst = fs::canonicalize(destination)?;
    if canon_src == canon_dst
        || canon_src.starts_with(&canon_dst)
        || canon_dst.starts_with(&canon_src)
    {
        return Err(CoreError::NestedPaths);
    }
    Ok(())
}

pub fn compute_blake3_file(path: &Path, cancel_flag: &AtomicBool) -> Result<[u8; 32], CoreError> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; HASH_BUF_SIZE];

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    Ok(*hasher.finalize().as_bytes())
}

fn is_fat32_fs(fs_type: &str) -> bool {
    matches!(fs_type.to_lowercase().as_str(), "vfat" | "fat32" | "msdos")
}

fn is_windows_style_fs(fs_type: &str) -> bool {
    matches!(
        fs_type.to_lowercase().as_str(),
        "vfat" | "fat32" | "msdos" | "exfat" | "ntfs" | "ntfs3" | "fuseblk"
    )
}

fn has_illegal_windows_chars(relative_path: &str) -> Option<String> {
    for segment in relative_path.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment.ends_with(' ') || segment.ends_with('.') {
            return Some(format!(
                "Segment '{segment}' ends with a space or dot (unsupported on FAT32/exFAT/NTFS)"
            ));
        }
        for ch in segment.chars() {
            if matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|') || (ch as u32) < 32 {
                return Some(format!(
                    "Filename contains illegal character '{ch}' for FAT32/exFAT/NTFS"
                ));
            }
        }
    }
    None
}

pub fn scan_and_diff<F>(
    request: &ScanRequest,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> Result<ScanResult, CoreError>
where
    F: FnMut(ScanProgressEvent),
{
    let start = Instant::now();
    let src_root = Path::new(&request.source);
    let dst_root = Path::new(&request.destination);

    validate_source_dest_paths(src_root, dst_root)?;

    let ignore = IgnoreMatcher::from_patterns(&request.ignore_patterns, true)?;
    let scan_opts = ScanOptions {
        respect_ignore_files: request.respect_ignore_files,
        collect_empty_dirs: request.sync_empty_dirs,
        symlink_policy: request.symlink_policy,
    };

    let src_scan = scan_directory_with_options(
        src_root,
        &ignore,
        &scan_opts,
        ScanPhase::ScanningSource,
        cancel_flag,
        &mut on_progress,
    )?;
    let dst_scan = scan_directory_with_options(
        dst_root,
        &ignore,
        &scan_opts,
        ScanPhase::ScanningDestination,
        cancel_flag,
        &mut on_progress,
    )?;

    let empty_dirs_to_create: Vec<String> = if request.sync_empty_dirs {
        src_scan
            .empty_dirs
            .iter()
            .filter(|rel| !dst_root.join(rel).is_dir())
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let dest_space = get_disk_space(dst_root).unwrap_or(crate::models::DiskSpace {
        total_bytes: 0,
        free_bytes: 0,
        fs_type: "unknown".to_string(),
    });
    let source_is_mtp = is_mtp_path(src_root);
    let dest_is_mtp = is_mtp_path(dst_root);
    let dest_is_network = is_network_path(dst_root);

    let mut warnings = src_scan.warnings;
    warnings.extend(dst_scan.warnings);

    // Detect case-insensitive collisions on FAT32/exFAT/NTFS destinations
    let mut case_collisions: HashSet<String> = HashSet::new();
    if is_windows_style_fs(&dest_space.fs_type) {
        let mut by_lower: HashMap<String, Vec<&String>> = HashMap::new();
        for rel_path in src_scan.files.keys() {
            by_lower
                .entry(rel_path.to_lowercase())
                .or_default()
                .push(rel_path);
        }
        for group in by_lower.values() {
            if group.len() > 1 {
                for p in group {
                    case_collisions.insert((*p).clone());
                    warnings.push(ScanWarning {
                        kind: WarningKind::CaseCollision,
                        relative_path: (*p).clone(),
                        message: format!(
                            "Case-insensitive filename collision on {} destination",
                            dest_space.fs_type
                        ),
                    });
                }
            }
        }
    }

    let mut entries = Vec::with_capacity(src_scan.files.len() + dst_scan.files.len());
    let mut hashed_count: usize = 0;
    let mut last_hash_emit = Instant::now();

    // When scanning an encrypted vault destination, index `<plain_rel> -> <enc_rel>` so
    // incremental encrypted backups skip unchanged files and Mirror mode never deletes them.
    let mut encrypted_dst_map: HashMap<String, String> = HashMap::new();
    let mut matched_enc_dst: HashSet<String> = HashSet::new();
    if request.encrypted_mode {
        for dst_rel in dst_scan.files.keys() {
            if let Some(plain) = strip_encrypted_ext(dst_rel) {
                encrypted_dst_map.insert(plain.to_string(), dst_rel.clone());
            }
        }
    }

    for (rel_path, src_file) in &src_scan.files {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }

        let (status, dst_size, dst_mtime) = if request.encrypted_mode {
            match encrypted_dst_map.get(rel_path) {
                None => (DiffStatus::New, None, None),
                Some(enc_rel) => {
                    matched_enc_dst.insert(enc_rel.clone());
                    let enc_path = dst_root.join(enc_rel);
                    match read_vault_header(&enc_path) {
                        Ok(hdr) => {
                            let st = if src_file.size != hdr.orig_size {
                                DiffStatus::Modified
                            } else {
                                match request.compare_method {
                                    CompareMethod::SizeOnly => DiffStatus::Identical,
                                    CompareMethod::FastMetadata | CompareMethod::ContentHash => {
                                        if (src_file.mtime - hdr.orig_mtime).abs()
                                            > MTIME_TOLERANCE_SECS
                                        {
                                            DiffStatus::Modified
                                        } else {
                                            DiffStatus::Identical
                                        }
                                    }
                                }
                            };
                            (st, Some(hdr.orig_size), Some(hdr.orig_mtime))
                        }
                        Err(_) => {
                            let raw_sz = dst_scan.files.get(enc_rel).map(|f| f.size);
                            let raw_mt = dst_scan.files.get(enc_rel).map(|f| f.mtime);
                            (DiffStatus::Modified, raw_sz, raw_mt)
                        }
                    }
                }
            }
        } else {
            match dst_scan.files.get(rel_path) {
                None => (DiffStatus::New, None, None),
                Some(dst_file) => {
                    let st = if src_file.size != dst_file.size {
                        DiffStatus::Modified
                    } else {
                        match request.compare_method {
                            CompareMethod::SizeOnly => DiffStatus::Identical,
                            CompareMethod::FastMetadata => {
                                if (src_file.mtime - dst_file.mtime).abs() > MTIME_TOLERANCE_SECS {
                                    DiffStatus::Modified
                                } else {
                                    DiffStatus::Identical
                                }
                            }
                            CompareMethod::ContentHash => {
                                // Lazy two-phase BLAKE3: only hash when both files exist AND sizes match
                                hashed_count += 1;
                                if hashed_count % 25 == 0
                                    || last_hash_emit.elapsed().as_millis() >= 60
                                {
                                    on_progress(ScanProgressEvent {
                                        phase: ScanPhase::Hashing,
                                        files_scanned: hashed_count,
                                        current_path: rel_path.clone(),
                                    });
                                    last_hash_emit = Instant::now();
                                }
                                let src_hash =
                                    compute_blake3_file(&src_root.join(rel_path), cancel_flag)?;
                                let dst_hash =
                                    compute_blake3_file(&dst_root.join(rel_path), cancel_flag)?;
                                if src_hash == dst_hash {
                                    DiffStatus::Identical
                                } else {
                                    DiffStatus::Modified
                                }
                            }
                        }
                    };
                    (st, Some(dst_file.size), Some(dst_file.mtime))
                }
            }
        };

        // Check destination filesystem compatibility for files that will be written
        let mut compatibility_issue: Option<String> = None;
        let mut blocking_compat = false;

        if matches!(status, DiffStatus::New | DiffStatus::Modified) {
            if is_fat32_fs(&dest_space.fs_type) && src_file.size > FAT32_MAX_FILE_SIZE {
                let msg = "Exceeds FAT32 4 GiB single-file limit".to_string();
                warnings.push(ScanWarning {
                    kind: WarningKind::Fat32SizeLimit,
                    relative_path: rel_path.clone(),
                    message: msg.clone(),
                });
                compatibility_issue = Some(msg);
                blocking_compat = true;
            } else if is_windows_style_fs(&dest_space.fs_type) {
                if let Some(msg) = has_illegal_windows_chars(rel_path) {
                    warnings.push(ScanWarning {
                        kind: WarningKind::IllegalChar,
                        relative_path: rel_path.clone(),
                        message: msg.clone(),
                    });
                    compatibility_issue = Some(msg);
                    blocking_compat = true;
                } else if case_collisions.contains(rel_path) {
                    compatibility_issue = Some(format!(
                        "Case-insensitive collision on {} destination",
                        dest_space.fs_type
                    ));
                }
            }
        }

        let default_selected =
            !blocking_compat && matches!(status, DiffStatus::New | DiffStatus::Modified);

        entries.push(DiffEntry {
            relative_path: rel_path.clone(),
            file_name: src_file.file_name.clone(),
            status,
            src_size: Some(src_file.size),
            dst_size,
            src_mtime: Some(src_file.mtime),
            dst_mtime,
            default_selected,
            compatibility_issue,
            compatibility_blocking: blocking_compat,
            moved_from: None,
        });
    }

    for (rel_path, dst_file) in &dst_scan.files {
        if request.encrypted_mode {
            if matched_enc_dst.contains(rel_path) {
                continue;
            }
        } else if src_scan.files.contains_key(rel_path) {
            continue;
        }
        entries.push(DiffEntry {
            relative_path: rel_path.clone(),
            file_name: dst_file.file_name.clone(),
            status: DiffStatus::DestinationOnly,
            src_size: None,
            dst_size: Some(dst_file.size),
            src_mtime: None,
            dst_mtime: Some(dst_file.mtime),
            default_selected: request.mode == SyncMode::Mirror,
            compatibility_issue: None,
            compatibility_blocking: false,
            moved_from: None,
        });
    }

    // Phase 3: Smart Move & Rename detection (pairs New + DestinationOnly with matching fingerprint)
    if request.detect_moves && !request.encrypted_mode {
        let _ = detect_moves_and_renames(
            src_root,
            dst_root,
            &mut entries,
            cancel_flag,
            &mut on_progress,
        )?;
    }

    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let mut summary = DiffSummary::default();
    let mut net_delta_bytes: i128 = 0;
    let mut max_overwrite_size: u64 = 0;

    for e in &entries {
        match e.status {
            DiffStatus::New => {
                let sz = e.src_size.unwrap_or(0);
                summary.new_count += 1;
                summary.new_bytes = summary.new_bytes.saturating_add(sz);
                if e.default_selected {
                    summary.transfer_bytes = summary.transfer_bytes.saturating_add(sz);
                    net_delta_bytes += sz as i128;
                }
            }
            DiffStatus::Modified => {
                let src_sz = e.src_size.unwrap_or(0);
                let dst_sz = e.dst_size.unwrap_or(0);
                summary.modified_count += 1;
                summary.modified_bytes = summary.modified_bytes.saturating_add(src_sz);
                if e.default_selected {
                    summary.transfer_bytes = summary.transfer_bytes.saturating_add(src_sz);
                    net_delta_bytes += (src_sz as i128) - (dst_sz as i128);
                    if src_sz > max_overwrite_size {
                        max_overwrite_size = src_sz;
                    }
                }
            }
            DiffStatus::Identical => {
                summary.identical_count += 1;
                summary.identical_bytes = summary
                    .identical_bytes
                    .saturating_add(e.src_size.unwrap_or(0));
            }
            DiffStatus::DestinationOnly => {
                summary.dest_only_count += 1;
                summary.dest_only_bytes = summary
                    .dest_only_bytes
                    .saturating_add(e.dst_size.unwrap_or(0));
            }
            DiffStatus::Moved => {
                summary.moved_count += 1;
                summary.moved_bytes = summary
                    .moved_bytes
                    .saturating_add(e.src_size.unwrap_or(0));
            }
        }
    }

    let positive_delta = if net_delta_bytes > 0 {
        net_delta_bytes as u64
    } else {
        0
    };
    summary.required_free_bytes = positive_delta.saturating_add(max_overwrite_size);
    summary.scan_duration_ms = start.elapsed().as_millis() as u64;
    summary.warning_count = warnings.len();

    Ok(ScanResult {
        scan_id: next_scan_id(),
        entries,
        summary,
        dest_fs_type: dest_space.fs_type,
        dest_free_bytes: dest_space.free_bytes,
        dest_total_bytes: dest_space.total_bytes,
        source_is_mtp,
        dest_is_mtp,
        dest_is_network,
        empty_dirs_to_create,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SymlinkPolicy;
    use filetime::{set_file_mtime, FileTime};
    use tempfile::tempdir;

    #[test]
    fn classifies_all_four_statuses_and_2s_tolerance() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        // New
        fs::write(src.path().join("new.txt"), b"abc").unwrap();

        // Identical within 2s tolerance
        let id_src = src.path().join("same.txt");
        let id_dst = dst.path().join("same.txt");
        fs::write(&id_src, b"12345").unwrap();
        fs::write(&id_dst, b"12345").unwrap();
        set_file_mtime(&id_src, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();
        set_file_mtime(&id_dst, FileTime::from_unix_time(1_700_000_002, 0)).unwrap();

        // Modified (> 2s mtime diff)
        let mod_src = src.path().join("changed.txt");
        let mod_dst = dst.path().join("changed.txt");
        fs::write(&mod_src, b"hello").unwrap();
        fs::write(&mod_dst, b"world").unwrap();
        set_file_mtime(&mod_src, FileTime::from_unix_time(1_700_000_010, 0)).unwrap();
        set_file_mtime(&mod_dst, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();

        // Dest only
        fs::write(dst.path().join("orphan.txt"), b"old").unwrap();

        let req = ScanRequest {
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
        };
        let cancel = AtomicBool::new(false);
        let res = scan_and_diff(&req, &cancel, |_| {}).unwrap();

        assert_eq!(res.summary.new_count, 1);
        assert_eq!(res.summary.identical_count, 1);
        assert_eq!(res.summary.modified_count, 1);
        assert_eq!(res.summary.dest_only_count, 1);

        let orphan = res
            .entries
            .iter()
            .find(|e| e.relative_path == "orphan.txt")
            .unwrap();
        assert!(!orphan.default_selected);
    }

    #[test]
    fn size_only_ignores_timestamp_drift_for_mtp() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let a = src.path().join("photo.jpg");
        let b = dst.path().join("photo.jpg");
        fs::write(&a, b"same-size-bytes").unwrap();
        fs::write(&b, b"same-size-bytes").unwrap();
        set_file_mtime(&a, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();
        set_file_mtime(&b, FileTime::from_unix_time(1_700_028_800, 0)).unwrap(); // +8 hours timezone drift

        let req = ScanRequest {
            source: src.path().to_string_lossy().into_owned(),
            destination: dst.path().to_string_lossy().into_owned(),
            mode: SyncMode::SafeCopy,
            compare_method: CompareMethod::SizeOnly,
            ignore_patterns: vec![],
            detect_moves: false,
            encrypted_mode: false,
            respect_ignore_files: false,
            sync_empty_dirs: false,
            symlink_policy: SymlinkPolicy::Skip,
        };
        let cancel = AtomicBool::new(false);
        let res = scan_and_diff(&req, &cancel, |_| {}).unwrap();
        assert_eq!(res.summary.identical_count, 1);
        assert_eq!(res.summary.modified_count, 0);
    }

    #[test]
    fn lazy_blake3_detects_same_size_same_mtime_content_change() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let a = src.path().join("secret.bin");
        let b = dst.path().join("secret.bin");
        fs::write(&a, b"AAAA").unwrap();
        fs::write(&b, b"AAAB").unwrap();
        set_file_mtime(&a, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();
        set_file_mtime(&b, FileTime::from_unix_time(1_700_000_000, 0)).unwrap();

        // Also add a New file to confirm hashing phase is only invoked for the 1 matching-size pair
        fs::write(src.path().join("only_in_src.bin"), b"brand new").unwrap();

        let req = ScanRequest {
            source: src.path().to_string_lossy().into_owned(),
            destination: dst.path().to_string_lossy().into_owned(),
            mode: SyncMode::SafeCopy,
            compare_method: CompareMethod::ContentHash,
            ignore_patterns: vec![],
            detect_moves: false,
            encrypted_mode: false,
            respect_ignore_files: false,
            sync_empty_dirs: false,
            symlink_policy: SymlinkPolicy::Skip,
        };
        let cancel = AtomicBool::new(false);
        let res = scan_and_diff(&req, &cancel, |_| {}).unwrap();

        assert_eq!(res.summary.modified_count, 1);
        assert_eq!(res.summary.new_count, 1);
        assert_eq!(res.summary.identical_count, 0);
    }

    #[test]
    fn rejects_nested_directories() {
        let parent = tempdir().unwrap();
        let child = parent.path().join("sub");
        fs::create_dir(&child).unwrap();

        let err = validate_source_dest_paths(parent.path(), &child).unwrap_err();
        assert!(matches!(err, CoreError::NestedPaths));
    }

    #[test]
    fn detects_illegal_windows_chars() {
        assert!(has_illegal_windows_chars("dir/file:1.txt").is_some());
        assert!(has_illegal_windows_chars("dir/trailing. ").is_some());
        assert!(has_illegal_windows_chars("dir/normal_file-2026.jpg").is_none());
    }

    #[test]
    fn encrypted_mode_matches_vault_headers_and_preserves_in_mirror() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let src_file = src.path().join("secret.txt");
        fs::write(&src_file, b"top-secret-payload").unwrap();
        let enc_dst = crate::crypto::encrypted_dest_path(&dst.path().join("secret.txt"));

        let cancel = AtomicBool::new(false);
        crate::crypto::encrypt_file_atomic(&src_file, &enc_dst, "pass123", &cancel, &mut |_| {})
            .unwrap();

        // Also place a truly orphaned encrypted file in dst
        fs::write(dst.path().join("old_orphan.txt.brosync.enc"), b"orphan").unwrap();

        let res = scan_and_diff(
            &ScanRequest {
                source: src.path().to_string_lossy().into_owned(),
                destination: dst.path().to_string_lossy().into_owned(),
                mode: SyncMode::Mirror,
                compare_method: CompareMethod::FastMetadata,
                ignore_patterns: vec![],
                detect_moves: true,
                encrypted_mode: true,
                respect_ignore_files: false,
                sync_empty_dirs: false,
                symlink_policy: SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // secret.txt matches secret.txt.brosync.enc via BSENC1 header -> Identical (NOT New, NOT deleted!)
        assert_eq!(res.summary.identical_count, 1);
        assert_eq!(res.summary.new_count, 0);
        assert_eq!(res.summary.modified_count, 0);
        assert_eq!(res.summary.dest_only_count, 1);
        assert_eq!(
            res.entries
                .iter()
                .find(|e| e.status == DiffStatus::DestinationOnly)
                .unwrap()
                .relative_path,
            "old_orphan.txt.brosync.enc"
        );
    }
}
