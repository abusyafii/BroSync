use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use filetime::{set_file_mtime, FileTime};
use walkdir::WalkDir;

use crate::models::{ArchiveRetentionPolicy, ArchivedVersion, CoreError};

pub const ARCHIVE_DIR_NAME: &str = "_BroSync_Archive";

/// Format a snapshot directory name as `YYYY-MM-DD_HHMMSS` (UTC) without external date crates.
pub fn format_snapshot_timestamp(unix_secs: i64) -> String {
    let secs = unix_secs.max(0);
    let days_since_epoch = secs / 86_400;
    let sod = secs % 86_400;
    let hour = sod / 3600;
    let minute = (sod % 3600) / 60;
    let second = sod % 60;

    // Howard Hinnant civil-from-days algorithm
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}_{hour:02}{minute:02}{second:02}")
}

pub fn current_snapshot_id() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_snapshot_timestamp(secs)
}

/// Move an existing file in `dest_root` into `<dest_root>/_BroSync_Archive/<snapshot_id>/<relative_path>`.
pub fn archive_existing_file(
    dest_root: &Path,
    relative_path: &str,
    snapshot_id: &str,
) -> Result<PathBuf, CoreError> {
    let existing = dest_root.join(relative_path);
    if !existing.is_file() {
        return Err(CoreError::PathNotFound(existing.display().to_string()));
    }

    let archive_target = dest_root
        .join(ARCHIVE_DIR_NAME)
        .join(snapshot_id)
        .join(relative_path);

    if let Some(parent) = archive_target.parent() {
        fs::create_dir_all(parent)?;
    }

    // Prefer instant atomic fs::rename on the same drive; fall back to copy + remove on EXDEV
    match fs::rename(&existing, &archive_target) {
        Ok(()) => Ok(archive_target),
        Err(_) => {
            let meta = fs::metadata(&existing)?;
            let mtime = meta.modified().ok().map(FileTime::from_system_time);
            fs::copy(&existing, &archive_target)?;
            if let Some(mt) = mtime {
                let _ = set_file_mtime(&archive_target, mt);
            }
            fs::remove_file(&existing)?;
            Ok(archive_target)
        }
    }
}

/// List all archived versions under `<dest_root>/_BroSync_Archive`, newest snapshots first.
pub fn list_archived_versions(dest_root: &Path) -> Result<Vec<ArchivedVersion>, CoreError> {
    let archive_root = dest_root.join(ARCHIVE_DIR_NAME);
    if !archive_root.is_dir() {
        return Ok(Vec::new());
    }

    let mut versions = Vec::new();
    let Ok(snapshots) = fs::read_dir(&archive_root) else {
        return Ok(versions);
    };

    for snap_entry in snapshots.flatten() {
        if !snap_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let snapshot_id = snap_entry.file_name().to_string_lossy().into_owned();
        let snap_path = snap_entry.path();

        for entry in WalkDir::new(&snap_path).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(&snap_path) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            versions.push(ArchivedVersion {
                snapshot_id: snapshot_id.clone(),
                relative_path: rel_str,
                file_name: entry.file_name().to_string_lossy().into_owned(),
                archive_file_path: entry.path().to_string_lossy().into_owned(),
                size_bytes: meta.len(),
                mtime,
            });
        }
    }

    // Newest snapshots first, then alphabetical relative path
    versions.sort_by(|a, b| {
        b.snapshot_id
            .cmp(&a.snapshot_id)
            .then_with(|| a.relative_path.cmp(&b.relative_path))
    });

    Ok(versions)
}

/// Atomically restore an archived version back into `target_root/<relative_path>`.
pub fn restore_archived_version(
    archive_file_path: &Path,
    target_root: &Path,
    relative_path: &str,
) -> Result<PathBuf, CoreError> {
    if !archive_file_path.is_file() {
        return Err(CoreError::PathNotFound(
            archive_file_path.display().to_string(),
        ));
    }
    if !target_root.is_dir() {
        return Err(CoreError::NotADirectory(target_root.display().to_string()));
    }
    if Path::new(relative_path)
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir))
    {
        return Err(CoreError::Other(
            "Invalid relative path for archive restore".to_string(),
        ));
    }

    let final_target = target_root.join(relative_path);
    if let Some(parent) = final_target.parent() {
        fs::create_dir_all(parent)?;
    }

    let file_name = final_target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "restored".to_string());
    let tmp_target = final_target.with_file_name(format!(".brosync.{file_name}.tmp"));

    let meta = fs::metadata(archive_file_path)?;
    let mtime = meta.modified().ok().map(FileTime::from_system_time);

    fs::copy(archive_file_path, &tmp_target)?;
    if let Some(mt) = mtime {
        let _ = set_file_mtime(&tmp_target, mt);
    }
    fs::rename(&tmp_target, &final_target)?;
    Ok(final_target)
}

fn prune_empty_archive_dirs(root: &Path) {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.depth() > 0 && e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    // Deepest first
    dirs.sort_by_key(|b| std::cmp::Reverse(b.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(&d);
    }
}

/// Apply retention policy (`max_versions_per_file`, `max_age_days`, `max_total_bytes`) to `_BroSync_Archive`.
pub fn prune_archive(
    dest_root: &Path,
    policy: &ArchiveRetentionPolicy,
) -> Result<usize, CoreError> {
    let archive_root = dest_root.join(ARCHIVE_DIR_NAME);
    if !archive_root.is_dir() {
        return Ok(0);
    }

    let mut versions = list_archived_versions(dest_root)?;
    let mut removed_count = 0usize;

    // 1. Prune by max age (using file mtime / snapshot age)
    if let Some(max_days) = policy.max_age_days {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let cutoff = now.saturating_sub((max_days as i64).saturating_mul(86_400));

        versions.retain(|v| {
            let snap_path = archive_root.join(&v.snapshot_id);
            let snap_mtime = fs::metadata(&snap_path)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(v.mtime);

            if snap_mtime < cutoff
                && v.mtime < cutoff
                && fs::remove_file(&v.archive_file_path).is_ok()
            {
                removed_count += 1;
                return false;
            }
            true
        });
    }

    // 2. Prune by max_versions_per_file (versions is already sorted newest snapshot first)
    if let Some(max_per_file) = policy.max_versions_per_file {
        let mut counts: HashMap<String, usize> = HashMap::new();
        versions.retain(|v| {
            let c = counts.entry(v.relative_path.clone()).or_insert(0);
            *c += 1;
            if *c > max_per_file && fs::remove_file(&v.archive_file_path).is_ok() {
                removed_count += 1;
                return false;
            }
            true
        });
    }

    // 3. Prune by max_total_bytes (oldest snapshots first)
    if let Some(max_bytes) = policy.max_total_bytes {
        let mut total_bytes: u64 = versions.iter().map(|v| v.size_bytes).sum();
        if total_bytes > max_bytes {
            // Sort oldest first
            versions.sort_by(|a, b| a.snapshot_id.cmp(&b.snapshot_id));
            for v in &versions {
                if total_bytes <= max_bytes {
                    break;
                }
                if fs::remove_file(&v.archive_file_path).is_ok() {
                    total_bytes = total_bytes.saturating_sub(v.size_bytes);
                    removed_count += 1;
                }
            }
        }
    }

    prune_empty_archive_dirs(&archive_root);
    Ok(removed_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn archives_lists_restores_and_prunes_versions() {
        let dst = tempdir().unwrap();
        let target_restore = tempdir().unwrap();

        fs::create_dir_all(dst.path().join("docs")).unwrap();
        fs::write(dst.path().join("docs/note.txt"), b"v1").unwrap();
        archive_existing_file(dst.path(), "docs/note.txt", "2026-01-01_100000").unwrap();
        assert!(!dst.path().join("docs/note.txt").exists());

        fs::write(dst.path().join("docs/note.txt"), b"v2").unwrap();
        archive_existing_file(dst.path(), "docs/note.txt", "2026-01-02_100000").unwrap();

        fs::write(dst.path().join("docs/note.txt"), b"v3").unwrap();
        archive_existing_file(dst.path(), "docs/note.txt", "2026-01-03_100000").unwrap();

        let versions = list_archived_versions(dst.path()).unwrap();
        assert_eq!(versions.len(), 3);
        assert_eq!(versions[0].snapshot_id, "2026-01-03_100000");

        // Restore v1 to a separate directory
        let v1 = versions
            .iter()
            .find(|v| v.snapshot_id == "2026-01-01_100000")
            .unwrap();
        restore_archived_version(
            Path::new(&v1.archive_file_path),
            target_restore.path(),
            &v1.relative_path,
        )
        .unwrap();
        assert_eq!(
            fs::read(target_restore.path().join("docs/note.txt")).unwrap(),
            b"v1"
        );

        // Prune to keep max 2 versions
        let removed = prune_archive(
            dst.path(),
            &ArchiveRetentionPolicy {
                max_versions_per_file: Some(2),
                max_age_days: None,
                max_total_bytes: None,
            },
        )
        .unwrap();
        assert_eq!(removed, 1);

        let remaining = list_archived_versions(dst.path()).unwrap();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].snapshot_id, "2026-01-03_100000");
        assert_eq!(remaining[1].snapshot_id, "2026-01-02_100000");
    }
}
