use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
fn metadata_dev_id(meta: &std::fs::Metadata) -> u64 {
    meta.dev()
}

#[cfg(not(unix))]
fn metadata_dev_id(_meta: &std::fs::Metadata) -> u64 {
    0
}

use crate::differ::compute_blake3_file;
use crate::drives::is_mtp_path;
use crate::models::{CoreError, DiffEntry, DiffStatus, ScanPhase, ScanProgressEvent};

const SAMPLE_WINDOW: u64 = 64 * 1024; // 64 KB
const QUICK_FULL_THRESHOLD: u64 = SAMPLE_WINDOW * 3; // 192 KB

/// Fast two-stage fingerprint: BLAKE3(first 64 KB + middle 64 KB + last 64 KB) for large files,
/// or full file BLAKE3 for files <= 192 KB.
pub fn quick_fingerprint(path: &Path, size: u64, cancel_flag: &AtomicBool) -> Result<[u8; 32], CoreError> {
    if size <= QUICK_FULL_THRESHOLD {
        return compute_blake3_file(path, cancel_flag);
    }

    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; SAMPLE_WINDOW as usize];

    let offsets = [0u64, (size / 2).saturating_sub(SAMPLE_WINDOW / 2), size - SAMPLE_WINDOW];
    for offset in offsets {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut remaining = SAMPLE_WINDOW as usize;
        let mut pos = 0usize;
        while remaining > 0 {
            let n = file.read(&mut buf[pos..pos + remaining])?;
            if n == 0 {
                break;
            }
            pos += n;
            remaining -= n;
        }
        hasher.update(&buf[..pos]);
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Detect moved/renamed files by pairing `New` (in Source) and `DestinationOnly` (in Destination)
/// entries that share the exact same byte size > 0, matching quick fingerprint, and full BLAKE3 confirmation.
///
/// Handles 1-to-many safely: if 1 `DestinationOnly` file matches multiple `New` files (moved + duplicated),
/// pairs ONE target as `DiffStatus::Moved` (instant `fs::rename`) and leaves the extra copies as `DiffStatus::New`.
pub fn detect_moves_and_renames<F>(
    src_root: &Path,
    dst_root: &Path,
    entries: &mut Vec<DiffEntry>,
    cancel_flag: &AtomicBool,
    on_progress: &mut F,
) -> Result<usize, CoreError>
where
    F: FnMut(ScanProgressEvent),
{
    // Skip move detection on MTP mounts where cross-directory fs::rename is unreliable
    if is_mtp_path(dst_root) || is_mtp_path(src_root) {
        return Ok(0);
    }

    // Verify destination root device ID so we only pair moves on the same filesystem
    let dst_root_dev = match std::fs::metadata(dst_root) {
        Ok(m) => metadata_dev_id(&m),
        Err(_) => return Ok(0),
    };

    // Group indices of candidate New and DestinationOnly entries by exact non-zero size
    let mut new_by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut orphan_by_size: HashMap<u64, Vec<usize>> = HashMap::new();

    for (idx, entry) in entries.iter().enumerate() {
        match entry.status {
            DiffStatus::New => {
                if let Some(sz) = entry.src_size {
                    if sz > 0 && entry.compatibility_issue.is_none() {
                        new_by_size.entry(sz).or_default().push(idx);
                    }
                }
            }
            DiffStatus::DestinationOnly => {
                if let Some(sz) = entry.dst_size {
                    if sz > 0 {
                        orphan_by_size.entry(sz).or_default().push(idx);
                    }
                }
            }
            _ => {}
        }
    }

    let mut matched_pairs: Vec<(usize, usize)> = Vec::new(); // (new_idx, orphan_idx)
    let mut consumed_orphans: HashSet<usize> = HashSet::new();
    let mut inspected = 0usize;

    for (size, new_indices) in &new_by_size {
        let Some(orphan_indices) = orphan_by_size.get(size) else {
            continue;
        };

        // Stage 1: Quick fingerprint for all orphan candidates of this size
        let mut orphan_by_quick: HashMap<[u8; 32], Vec<usize>> = HashMap::new();
        for &o_idx in orphan_indices {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            let orphan_path = dst_root.join(&entries[o_idx].relative_path);
            let Ok(meta) = std::fs::metadata(&orphan_path) else {
                continue;
            };
            // Ensure orphan is on the exact same filesystem (st_dev) as destination root (prevents EXDEV)
            if metadata_dev_id(&meta) != dst_root_dev {
                continue;
            }
            if let Ok(fp) = quick_fingerprint(&orphan_path, *size, cancel_flag) {
                orphan_by_quick.entry(fp).or_default().push(o_idx);
            }
        }

        if orphan_by_quick.is_empty() {
            continue;
        }

        // Cache full BLAKE3 hashes for orphans only if needed (> 192 KB)
        let mut orphan_full_hashes: HashMap<usize, [u8; 32]> = HashMap::new();

        for &n_idx in new_indices {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }
            inspected += 1;
            if inspected % 25 == 0 {
                on_progress(ScanProgressEvent {
                    phase: ScanPhase::DetectingMoves,
                    files_scanned: inspected,
                    current_path: entries[n_idx].relative_path.clone(),
                });
            }

            let src_path = src_root.join(&entries[n_idx].relative_path);
            let Ok(src_fp) = quick_fingerprint(&src_path, *size, cancel_flag) else {
                continue;
            };
            let Some(candidates) = orphan_by_quick.get(&src_fp) else {
                continue;
            };

            let mut src_full_hash: Option<[u8; 32]> = None;

            for &o_idx in candidates {
                if consumed_orphans.contains(&o_idx) {
                    continue;
                }

                // Stage 2: Full BLAKE3 confirmation for files > 192 KB
                let confirmed = if *size <= QUICK_FULL_THRESHOLD {
                    true
                } else {
                    let sh = match src_full_hash {
                        Some(h) => h,
                        None => match compute_blake3_file(&src_path, cancel_flag) {
                            Ok(h) => {
                                src_full_hash = Some(h);
                                h
                            }
                            Err(CoreError::Cancelled) => return Err(CoreError::Cancelled),
                            Err(_) => break,
                        },
                    };
                    let oh = match orphan_full_hashes.get(&o_idx) {
                        Some(h) => *h,
                        None => {
                            let op = dst_root.join(&entries[o_idx].relative_path);
                            match compute_blake3_file(&op, cancel_flag) {
                                Ok(h) => {
                                    orphan_full_hashes.insert(o_idx, h);
                                    h
                                }
                                Err(CoreError::Cancelled) => return Err(CoreError::Cancelled),
                                Err(_) => continue,
                            }
                        }
                    };
                    sh == oh
                };

                if confirmed {
                    consumed_orphans.insert(o_idx);
                    matched_pairs.push((n_idx, o_idx));
                    break;
                }
            }
        }
    }

    if matched_pairs.is_empty() {
        return Ok(0);
    }

    // Apply matches: transform New entry -> Moved { moved_from }, remove consumed DestinationOnly entries
    for &(n_idx, o_idx) in &matched_pairs {
        let old_path = entries[o_idx].relative_path.clone();
        let old_size = entries[o_idx].dst_size;
        let old_mtime = entries[o_idx].dst_mtime;
        let e = &mut entries[n_idx];
        e.status = DiffStatus::Moved;
        e.moved_from = Some(old_path);
        e.dst_size = old_size;
        e.dst_mtime = old_mtime;
        e.default_selected = true;
    }

    let mut idx = 0usize;
    entries.retain(|_| {
        let keep = !consumed_orphans.contains(&idx);
        idx += 1;
        keep
    });

    Ok(matched_pairs.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::differ::scan_and_diff;
    use crate::models::{CompareMethod, ScanRequest, SyncMode};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn detects_renamed_folder_and_handles_one_to_many_duplicates() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();

        let photo_bytes: Vec<u8> = (0..(220 * 1024)).map(|i| (i % 233) as u8).collect();

        // Destination has old path: Photos/beach.jpg
        fs::create_dir_all(dst.path().join("Photos")).unwrap();
        fs::write(dst.path().join("Photos/beach.jpg"), &photo_bytes).unwrap();

        // Source moved it to Archive/beach_renamed.jpg AND duplicated it to Favorites/beach_copy.jpg
        fs::create_dir_all(src.path().join("Archive")).unwrap();
        fs::create_dir_all(src.path().join("Favorites")).unwrap();
        fs::write(src.path().join("Archive/beach_renamed.jpg"), &photo_bytes).unwrap();
        fs::write(src.path().join("Favorites/beach_copy.jpg"), &photo_bytes).unwrap();

        let cancel = AtomicBool::new(false);
        let res = scan_and_diff(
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
                symlink_policy: crate::models::SymlinkPolicy::Skip,
            },
            &cancel,
            |_| {},
        )
        .unwrap();

        // Exactly 1 Moved + 1 New + 0 DestinationOnly!
        assert_eq!(res.summary.moved_count, 1);
        assert_eq!(res.summary.new_count, 1);
        assert_eq!(res.summary.dest_only_count, 0);

        let moved = res
            .entries
            .iter()
            .find(|e| e.status == DiffStatus::Moved)
            .unwrap();
        assert_eq!(moved.moved_from.as_deref(), Some("Photos/beach.jpg"));
    }
}
