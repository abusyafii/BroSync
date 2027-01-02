use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};

use crate::differ::compute_blake3_file;
use crate::history::default_data_dir;
use crate::models::{
    CatalogDriveRecord, CatalogSearchHit, CoreError, CrossDriveDuplicateGroup, DriveInfo,
    DriveScrubReport, ScrubIssue, ScrubProgressEvent, ScrubStatus,
};
use crate::scanner::ScannedFile;

pub fn default_catalog_db_path() -> PathBuf {
    default_data_dir().join("brosync.db")
}

fn open_db(db_path: &Path) -> Result<Connection, CoreError> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(db_path).map_err(|e| CoreError::Database(e.to_string()))?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS drives (
            uuid TEXT PRIMARY KEY,
            label TEXT NOT NULL,
            serial TEXT,
            fs_type TEXT NOT NULL,
            total_bytes INTEGER NOT NULL,
            last_free_bytes INTEGER NOT NULL,
            last_seen_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS catalog_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            drive_uuid TEXT NOT NULL REFERENCES drives(uuid) ON DELETE CASCADE,
            root_subpath TEXT NOT NULL,
            relative_path TEXT NOT NULL,
            file_name TEXT NOT NULL,
            size_bytes INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            blake3_hash TEXT,
            indexed_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_catalog_drive_root
            ON catalog_entries(drive_uuid, root_subpath);
        CREATE INDEX IF NOT EXISTS idx_catalog_name_size
            ON catalog_entries(file_name, size_bytes);

        CREATE VIRTUAL TABLE IF NOT EXISTS catalog_fts USING fts5(
            file_name,
            relative_path,
            content='catalog_entries',
            content_rowid='id'
        );

        CREATE TRIGGER IF NOT EXISTS catalog_entries_ai AFTER INSERT ON catalog_entries BEGIN
            INSERT INTO catalog_fts(rowid, file_name, relative_path)
            VALUES (new.id, new.file_name, new.relative_path);
        END;

        CREATE TRIGGER IF NOT EXISTS catalog_entries_ad AFTER DELETE ON catalog_entries BEGIN
            INSERT INTO catalog_fts(catalog_fts, rowid, file_name, relative_path)
            VALUES ('delete', old.id, old.file_name, old.relative_path);
        END;

        CREATE TRIGGER IF NOT EXISTS catalog_entries_au AFTER UPDATE ON catalog_entries BEGIN
            INSERT INTO catalog_fts(catalog_fts, rowid, file_name, relative_path)
            VALUES ('delete', old.id, old.file_name, old.relative_path);
            INSERT INTO catalog_fts(rowid, file_name, relative_path)
            VALUES (new.id, new.file_name, new.relative_path);
        END;
        ",
    )
    .map_err(|e| CoreError::Database(e.to_string()))?;

    Ok(conn)
}

/// Upsert a drive and replace its indexed snapshot for `root_subpath` inside one atomic SQLite transaction.
pub fn index_drive_snapshot(
    db_path: &Path,
    drive: &DriveInfo,
    root_subpath: &str,
    files: &[ScannedFile],
) -> Result<usize, CoreError> {
    let Some(uuid) = drive.uuid.as_deref() else {
        return Ok(0);
    };

    let mut conn = open_db(db_path)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let normalized_root = root_subpath.trim_matches('/');

    let tx = conn
        .transaction()
        .map_err(|e| CoreError::Database(e.to_string()))?;

    tx.execute(
        "
        INSERT INTO drives (uuid, label, serial, fs_type, total_bytes, last_free_bytes, last_seen_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        ON CONFLICT(uuid) DO UPDATE SET
            label = excluded.label,
            serial = COALESCE(excluded.serial, drives.serial),
            fs_type = excluded.fs_type,
            total_bytes = excluded.total_bytes,
            last_free_bytes = excluded.last_free_bytes,
            last_seen_at = excluded.last_seen_at
        ",
        params![
            uuid,
            drive.name,
            drive.serial,
            drive.fs_type,
            drive.total_bytes as i64,
            drive.free_bytes as i64,
            now
        ],
    )
    .map_err(|e| CoreError::Database(e.to_string()))?;

    // Capture existing BLAKE3 hashes for unchanged files so re-indexing preserves cold-storage baselines
    let mut existing_hashes: HashMap<(String, i64, i64), String> = HashMap::new();
    {
        let mut hstmt = tx
            .prepare(
                "SELECT root_subpath, relative_path, size_bytes, mtime, blake3_hash
                 FROM catalog_entries
                 WHERE drive_uuid = ?1 AND blake3_hash IS NOT NULL",
            )
            .map_err(|e| CoreError::Database(e.to_string()))?;
        let rows = hstmt
            .query_map(params![uuid], |row| {
                let rs: String = row.get(0)?;
                let rp: String = row.get(1)?;
                let sz: i64 = row.get(2)?;
                let mt: i64 = row.get(3)?;
                let h: String = row.get(4)?;
                let full_rel = if rs.is_empty() {
                    rp
                } else {
                    format!("{rs}/{rp}")
                };
                Ok((full_rel, sz, mt, h))
            })
            .map_err(|e| CoreError::Database(e.to_string()))?;
        for r in rows.flatten() {
            existing_hashes.insert((r.0, r.1, r.2), r.3);
        }
    }

    // Replace previous entries without creating overlapping root/subpath duplicates
    if normalized_root.is_empty() {
        tx.execute(
            "DELETE FROM catalog_entries WHERE drive_uuid = ?1",
            params![uuid],
        )
        .map_err(|e| CoreError::Database(e.to_string()))?;
    } else {
        let prefix_like = format!("{normalized_root}/%");
        tx.execute(
            "
            DELETE FROM catalog_entries
            WHERE drive_uuid = ?1
              AND (
                root_subpath = ?2
                OR root_subpath LIKE ?3
                OR (root_subpath = '' AND (relative_path = ?2 OR relative_path LIKE ?3))
              )
            ",
            params![uuid, normalized_root, prefix_like],
        )
        .map_err(|e| CoreError::Database(e.to_string()))?;
    }

    {
        let mut stmt = tx
            .prepare(
                "
                INSERT INTO catalog_entries
                    (drive_uuid, root_subpath, relative_path, file_name, size_bytes, mtime, blake3_hash, indexed_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ",
            )
            .map_err(|e| CoreError::Database(e.to_string()))?;

        for f in files {
            let full_rel = if normalized_root.is_empty() {
                f.relative_path.clone()
            } else {
                format!("{normalized_root}/{}", f.relative_path)
            };
            let hash_to_store = f.blake3_hash.as_deref().or_else(|| {
                existing_hashes
                    .get(&(full_rel, f.size as i64, f.mtime))
                    .map(|s| s.as_str())
            });
            stmt.execute(params![
                uuid,
                normalized_root,
                f.relative_path,
                f.file_name,
                f.size as i64,
                f.mtime,
                hash_to_store,
                now
            ])
            .map_err(|e| CoreError::Database(e.to_string()))?;
        }
    }

    tx.commit().map_err(|e| CoreError::Database(e.to_string()))?;
    Ok(files.len())
}

pub fn list_catalog_drives(
    db_path: &Path,
    live_drives: &[DriveInfo],
) -> Result<Vec<CatalogDriveRecord>, CoreError> {
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let conn = open_db(db_path)?;

    let live_map: HashMap<&str, &DriveInfo> = live_drives
        .iter()
        .filter_map(|d| d.uuid.as_deref().map(|u| (u, d)))
        .collect();

    let mut stmt = conn
        .prepare(
            "
            SELECT
                d.uuid,
                d.label,
                d.serial,
                d.fs_type,
                d.total_bytes,
                d.last_free_bytes,
                d.last_seen_at,
                COUNT(c.id) AS file_count,
                COALESCE(SUM(c.size_bytes), 0) AS indexed_bytes
            FROM drives d
            LEFT JOIN catalog_entries c ON c.drive_uuid = d.uuid
            GROUP BY d.uuid
            ORDER BY d.last_seen_at DESC
            ",
        )
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let rows = stmt
        .query_map([], |row| {
            let uuid: String = row.get(0)?;
            let label: String = row.get(1)?;
            let serial: Option<String> = row.get(2)?;
            let fs_type: String = row.get(3)?;
            let total_bytes: i64 = row.get(4)?;
            let last_free_bytes: i64 = row.get(5)?;
            let last_seen_at: i64 = row.get(6)?;
            let file_count: i64 = row.get(7)?;
            let indexed_bytes: i64 = row.get(8)?;

            let live = live_map.get(uuid.as_str()).copied();
            Ok(CatalogDriveRecord {
                uuid,
                label: live.map(|l| l.name.clone()).unwrap_or(label),
                serial,
                fs_type,
                total_bytes: live
                    .map(|l| l.total_bytes)
                    .unwrap_or_else(|| total_bytes.max(0) as u64),
                last_free_bytes: live
                    .map(|l| l.free_bytes)
                    .unwrap_or_else(|| last_free_bytes.max(0) as u64),
                last_seen_at,
                file_count: file_count.max(0) as usize,
                indexed_bytes: indexed_bytes.max(0) as u64,
                is_online: live.is_some(),
                current_mount_point: live.map(|l| l.mount_point.clone()),
            })
        })
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| CoreError::Database(e.to_string()))?);
    }
    Ok(out)
}

fn build_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| {
            let clean: String = tok
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
                .collect();
            if clean.is_empty() {
                String::new()
            } else {
                format!("\"{clean}\"*")
            }
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Instant FTS5 search across all indexed offline & online drives.
pub fn search_catalog(
    db_path: &Path,
    query: &str,
    drive_uuid_filter: Option<&str>,
    live_drives: &[DriveInfo],
    limit: usize,
) -> Result<Vec<CatalogSearchHit>, CoreError> {
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let fts_q = build_fts_query(query);
    if fts_q.is_empty() {
        return Ok(Vec::new());
    }

    let conn = open_db(db_path)?;
    let online_uuids: std::collections::HashSet<&str> = live_drives
        .iter()
        .filter_map(|d| d.uuid.as_deref())
        .collect();

    let sql = if drive_uuid_filter.is_some() {
        "
        SELECT c.drive_uuid, d.label, c.root_subpath, c.relative_path, c.file_name,
               c.size_bytes, c.mtime, c.indexed_at
        FROM catalog_fts f
        JOIN catalog_entries c ON c.id = f.rowid
        JOIN drives d ON d.uuid = c.drive_uuid
        WHERE catalog_fts MATCH ?1 AND c.drive_uuid = ?2
        ORDER BY rank
        LIMIT ?3
        "
    } else {
        "
        SELECT c.drive_uuid, d.label, c.root_subpath, c.relative_path, c.file_name,
               c.size_bytes, c.mtime, c.indexed_at
        FROM catalog_fts f
        JOIN catalog_entries c ON c.id = f.rowid
        JOIN drives d ON d.uuid = c.drive_uuid
        WHERE catalog_fts MATCH ?1
        ORDER BY rank
        LIMIT ?2
        "
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let mut hits = Vec::new();
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<CatalogSearchHit> {
        let drive_uuid: String = row.get(0)?;
        let drive_online = online_uuids.contains(drive_uuid.as_str());
        Ok(CatalogSearchHit {
            drive_uuid,
            drive_label: row.get(1)?,
            drive_online,
            root_subpath: row.get(2)?,
            relative_path: row.get(3)?,
            file_name: row.get(4)?,
            size_bytes: row.get::<_, i64>(5)?.max(0) as u64,
            mtime: row.get(6)?,
            indexed_at: row.get(7)?,
        })
    };

    if let Some(uuid_f) = drive_uuid_filter {
        let rows = stmt
            .query_map(params![fts_q, uuid_f, limit as i64], map_row)
            .map_err(|e| CoreError::Database(e.to_string()))?;
        for r in rows {
            hits.push(r.map_err(|e| CoreError::Database(e.to_string()))?);
        }
    } else {
        let rows = stmt
            .query_map(params![fts_q, limit as i64], map_row)
            .map_err(|e| CoreError::Database(e.to_string()))?;
        for r in rows {
            hits.push(r.map_err(|e| CoreError::Database(e.to_string()))?);
        }
    }

    Ok(hits)
}

/// Find identical files (same filename + exact byte size >= min_size_bytes) duplicated across 2+ physical drives.
pub fn find_cross_drive_duplicates(
    db_path: &Path,
    min_size_bytes: u64,
    live_drives: &[DriveInfo],
    limit_groups: usize,
) -> Result<Vec<CrossDriveDuplicateGroup>, CoreError> {
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let conn = open_db(db_path)?;
    let online_uuids: std::collections::HashSet<&str> = live_drives
        .iter()
        .filter_map(|d| d.uuid.as_deref())
        .collect();

    let mut group_stmt = conn
        .prepare(
            "
            SELECT file_name, size_bytes
            FROM catalog_entries
            WHERE size_bytes >= ?1
            GROUP BY file_name, size_bytes
            HAVING COUNT(DISTINCT drive_uuid) >= 2
            ORDER BY size_bytes DESC
            LIMIT ?2
            ",
        )
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let groups: Vec<(String, u64)> = group_stmt
        .query_map(params![min_size_bytes as i64, limit_groups as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0) as u64))
        })
        .map_err(|e| CoreError::Database(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let mut detail_stmt = conn
        .prepare(
            "
            SELECT c.drive_uuid, d.label, c.root_subpath, c.relative_path, c.file_name,
                   c.size_bytes, c.mtime, c.indexed_at
            FROM catalog_entries c
            JOIN drives d ON d.uuid = c.drive_uuid
            WHERE c.file_name = ?1 AND c.size_bytes = ?2
            ORDER BY d.label, c.relative_path
            ",
        )
        .map_err(|e| CoreError::Database(e.to_string()))?;

    let mut out = Vec::with_capacity(groups.len());
    for (file_name, size_bytes) in groups {
        let locations: Vec<CatalogSearchHit> = detail_stmt
            .query_map(params![&file_name, size_bytes as i64], |row| {
                let drive_uuid: String = row.get(0)?;
                let drive_online = online_uuids.contains(drive_uuid.as_str());
                Ok(CatalogSearchHit {
                    drive_uuid,
                    drive_label: row.get(1)?,
                    drive_online,
                    root_subpath: row.get(2)?,
                    relative_path: row.get(3)?,
                    file_name: row.get(4)?,
                    size_bytes: row.get::<_, i64>(5)?.max(0) as u64,
                    mtime: row.get(6)?,
                    indexed_at: row.get(7)?,
                })
            })
            .map_err(|e| CoreError::Database(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Database(e.to_string()))?;

        out.push(CrossDriveDuplicateGroup {
            file_name,
            size_bytes,
            locations,
        });
    }

    Ok(out)
}

pub fn remove_catalog_drive(db_path: &Path, drive_uuid: &str) -> Result<bool, CoreError> {
    if !db_path.exists() {
        return Ok(false);
    }
    let conn = open_db(db_path)?;
    let affected = conn
        .execute("DELETE FROM drives WHERE uuid = ?1", params![drive_uuid])
        .map_err(|e| CoreError::Database(e.to_string()))?;
    Ok(affected > 0)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Cold-Storage Integrity Audit (Bit-Rot Scrub):
/// Streams through all cataloged entries for `drive_uuid` mounted at `mount_point`,
/// recomputes BLAKE3 checksums, and flags bit-rot (`Corrupted`), modified metadata, or missing files.
/// When `seed_missing_hashes` is true, files without a baseline BLAKE3 hash get hashed and saved for future audits.
pub fn verify_drive_integrity<F>(
    db_path: &Path,
    drive_uuid: &str,
    drive_label: &str,
    mount_point: &Path,
    seed_missing_hashes: bool,
    cancel_flag: &AtomicBool,
    mut on_progress: F,
) -> Result<DriveScrubReport, CoreError>
where
    F: FnMut(ScrubProgressEvent),
{
    let start = Instant::now();
    let mut report = DriveScrubReport {
        drive_uuid: drive_uuid.to_string(),
        drive_label: drive_label.to_string(),
        ..Default::default()
    };

    if !db_path.exists() {
        return Ok(report);
    }
    if !mount_point.is_dir() {
        return Err(CoreError::PathNotFound(mount_point.display().to_string()));
    }

    let mut conn = open_db(db_path)?;
    let entries: Vec<(i64, String, String, u64, i64, Option<String>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, root_subpath, relative_path, size_bytes, mtime, blake3_hash
                 FROM catalog_entries
                 WHERE drive_uuid = ?1
                 ORDER BY root_subpath, relative_path",
            )
            .map_err(|e| CoreError::Database(e.to_string()))?;
        let rows = stmt
            .query_map(params![drive_uuid], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?.max(0) as u64,
                    row.get::<_, i64>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            })
            .map_err(|e| CoreError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Database(e.to_string()))?
    };

    report.total_entries = entries.len();
    let mut hashes_to_seed: Vec<(i64, String)> = Vec::new();
    let mut last_emit = Instant::now();

    for (idx, (row_id, root_subpath, rel_path, expected_size, expected_mtime, stored_hash)) in
        entries.into_iter().enumerate()
    {
        if cancel_flag.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }

        let display_rel = if root_subpath.is_empty() {
            rel_path.clone()
        } else {
            format!("{root_subpath}/{rel_path}")
        };
        let disk_path = if root_subpath.is_empty() {
            mount_point.join(&rel_path)
        } else {
            mount_point.join(&root_subpath).join(&rel_path)
        };

        if idx == 0 || last_emit.elapsed().as_millis() >= 60 {
            on_progress(ScrubProgressEvent {
                checked_files: idx,
                total_files: report.total_entries,
                current_file: display_rel.clone(),
                corrupted_so_far: report.corrupted_count,
            });
            last_emit = Instant::now();
        }

        let meta = match fs::metadata(&disk_path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                report.missing_count += 1;
                report.issues.push(ScrubIssue {
                    relative_path: display_rel,
                    status: ScrubStatus::Missing,
                    expected_hash: stored_hash,
                    actual_hash: None,
                    message: "File no longer exists on drive".to_string(),
                });
                continue;
            }
            Err(e) => {
                report.unreadable_count += 1;
                report.issues.push(ScrubIssue {
                    relative_path: display_rel,
                    status: ScrubStatus::Unreadable,
                    expected_hash: stored_hash,
                    actual_hash: None,
                    message: format!("Cannot read file metadata: {e}"),
                });
                continue;
            }
        };

        let actual_size = meta.len();
        let actual_mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        if actual_size != expected_size || (actual_mtime - expected_mtime).abs() > 2 {
            report.modified_count += 1;
            report.issues.push(ScrubIssue {
                relative_path: display_rel,
                status: ScrubStatus::Modified,
                expected_hash: stored_hash,
                actual_hash: None,
                message: format!(
                    "Metadata changed since indexing (size {expected_size} -> {actual_size})"
                ),
            });
            continue;
        }

        match stored_hash {
            Some(expected_hex) => match compute_blake3_file(&disk_path, cancel_flag) {
                Ok(digest) => {
                    report.bytes_verified = report.bytes_verified.saturating_add(actual_size);
                    let actual_hex = hex_encode(&digest);
                    if actual_hex == expected_hex {
                        report.verified_ok += 1;
                    } else {
                        report.corrupted_count += 1;
                        report.issues.push(ScrubIssue {
                            relative_path: display_rel,
                            status: ScrubStatus::Corrupted,
                            expected_hash: Some(expected_hex),
                            actual_hash: Some(actual_hex),
                            message: "BIT-ROT DETECTED: size & timestamp unchanged, but BLAKE3 checksum failed!"
                                .to_string(),
                        });
                    }
                }
                Err(CoreError::Cancelled) => {
                    report.cancelled = true;
                    break;
                }
                Err(e) => {
                    report.unreadable_count += 1;
                    report.issues.push(ScrubIssue {
                        relative_path: display_rel,
                        status: ScrubStatus::Unreadable,
                        expected_hash: Some(expected_hex),
                        actual_hash: None,
                        message: format!("Read error during hash check: {e}"),
                    });
                }
            },
            None => {
                if seed_missing_hashes {
                    match compute_blake3_file(&disk_path, cancel_flag) {
                        Ok(digest) => {
                            report.bytes_verified = report.bytes_verified.saturating_add(actual_size);
                            hashes_to_seed.push((row_id, hex_encode(&digest)));
                            report.newly_hashed_count += 1;
                        }
                        Err(CoreError::Cancelled) => {
                            report.cancelled = true;
                            break;
                        }
                        Err(e) => {
                            report.unreadable_count += 1;
                            report.issues.push(ScrubIssue {
                                relative_path: display_rel,
                                status: ScrubStatus::Unreadable,
                                expected_hash: None,
                                actual_hash: None,
                                message: format!("Read error while seeding baseline hash: {e}"),
                            });
                        }
                    }
                } else {
                    report.unhashed_count += 1;
                }
            }
        }
    }

    if !hashes_to_seed.is_empty() {
        if let Ok(tx) = conn.transaction() {
            if let Ok(mut stmt) =
                tx.prepare("UPDATE catalog_entries SET blake3_hash = ?1 WHERE id = ?2")
            {
                for (id, hash) in hashes_to_seed {
                    let _ = stmt.execute(params![hash, id]);
                }
            }
            let _ = tx.commit();
        }
    }

    on_progress(ScrubProgressEvent {
        checked_files: report.total_entries,
        total_files: report.total_entries,
        current_file: String::new(),
        corrupted_so_far: report.corrupted_count,
    });

    report.duration_ms = start.elapsed().as_millis() as u64;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeviceKind;
    use filetime::{set_file_mtime, FileTime};
    use tempfile::tempdir;

    fn mock_drive(uuid: &str, name: &str) -> DriveInfo {
        DriveInfo {
            name: name.to_string(),
            mount_point: format!("/media/user/{name}"),
            fs_type: "exfat".to_string(),
            total_bytes: 2_000_000_000_000,
            free_bytes: 1_200_000_000_000,
            is_removable: true,
            kind: DeviceKind::ExternalDrive,
            uuid: Some(uuid.to_string()),
            serial: Some("SN-123".to_string()),
            is_rotational: Some(true),
        }
    }

    fn mock_file(rel: &str, name: &str, size: u64, mtime: i64) -> ScannedFile {
        ScannedFile {
            relative_path: rel.to_string(),
            file_name: name.to_string(),
            size,
            mtime,
            is_symlink: false,
            symlink_target: None,
            blake3_hash: None,
        }
    }

    #[test]
    fn indexes_searches_fts5_and_finds_cross_drive_duplicates() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("brosync.db");

        let d1 = mock_drive("UUID-WD-1", "WD_Passport_2TB");
        let d2 = mock_drive("UUID-SG-2", "Seagate_4TB");

        let files1 = vec![
            mock_file(
                "Clients/Client_Final_Render.mov",
                "Client_Final_Render.mov",
                500_000_000,
                1_760_000_000,
            ),
            mock_file("Docs/invoice_2026.pdf", "invoice_2026.pdf", 120_000, 1_760_000_100),
        ];
        let files2 = vec![mock_file(
            "Archive/Client_Final_Render.mov",
            "Client_Final_Render.mov",
            500_000_000,
            1_760_000_000,
        )];

        index_drive_snapshot(&db, &d1, "Backups", &files1).unwrap();
        index_drive_snapshot(&db, &d2, "Vault", &files2).unwrap();

        // Both drives unplugged -> search offline!
        let drives = list_catalog_drives(&db, &[]).unwrap();
        assert_eq!(drives.len(), 2);
        assert!(!drives[0].is_online);

        let hits = search_catalog(&db, "Client_Final", None, &[], 50).unwrap();
        assert_eq!(hits.len(), 2);

        let pdf_hits = search_catalog(&db, "invoice_2026", None, &[], 50).unwrap();
        assert_eq!(pdf_hits.len(), 1);
        assert_eq!(pdf_hits[0].drive_label, "WD_Passport_2TB");

        // Cross-drive duplicates
        let dupes = find_cross_drive_duplicates(&db, 1024, &[], 20).unwrap();
        assert_eq!(dupes.len(), 1);
        assert_eq!(dupes[0].file_name, "Client_Final_Render.mov");
        assert_eq!(dupes[0].locations.len(), 2);

        // Remove drive 1 -> cascade deletes entries & FTS
        assert!(remove_catalog_drive(&db, "UUID-WD-1").unwrap());
        let after = search_catalog(&db, "invoice_2026", None, &[], 50).unwrap();
        assert!(after.is_empty());
    }

    #[test]
    fn root_index_replaces_prior_subpath_without_duplicates() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("brosync.db");
        let d1 = mock_drive("UUID-WD-99", "WD_4TB");

        // First: backup auto-indexes subpath "Photos"
        index_drive_snapshot(
            &db,
            &d1,
            "Photos",
            &[mock_file("beach.jpg", "beach.jpg", 2048, 1_760_000_000)],
        )
        .unwrap();

        // Later: user indexes the full root mount of the same drive
        index_drive_snapshot(
            &db,
            &d1,
            "",
            &[mock_file("Photos/beach.jpg", "beach.jpg", 2048, 1_760_000_000)],
        )
        .unwrap();

        let hits = search_catalog(&db, "beach.jpg", None, &[], 20).unwrap();
        assert_eq!(hits.len(), 1);
        let drives = list_catalog_drives(&db, &[]).unwrap();
        assert_eq!(drives[0].file_count, 1);

        // And re-indexing subpath "Photos" replaces the root-indexed entry under Photos/ cleanly
        index_drive_snapshot(
            &db,
            &d1,
            "Photos",
            &[mock_file("beach.jpg", "beach.jpg", 2048, 1_760_000_000)],
        )
        .unwrap();
        let hits2 = search_catalog(&db, "beach.jpg", None, &[], 20).unwrap();
        assert_eq!(hits2.len(), 1);
    }

    #[test]
    fn bit_rot_scrub_seeds_hashes_and_detects_silent_corruption() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("brosync.db");
        let mount = dir.path().join("fake_hdd");
        fs::create_dir_all(&mount).unwrap();

        let file_path = mount.join("archive.bin");
        fs::write(&file_path, b"PERFECT_DATA_1234").unwrap();
        set_file_mtime(&file_path, FileTime::from_unix_time(1_760_000_000, 0)).unwrap();

        let mut d = mock_drive("UUID-COLD-1", "ColdArchive");
        d.mount_point = mount.to_string_lossy().into_owned();
        index_drive_snapshot(
            &db,
            &d,
            "",
            &[mock_file("archive.bin", "archive.bin", 17, 1_760_000_000)],
        )
        .unwrap();

        let cancel = AtomicBool::new(false);
        // Pass 1: seed baseline BLAKE3 hash
        let seed_rep =
            verify_drive_integrity(&db, "UUID-COLD-1", "ColdArchive", &mount, true, &cancel, |_| {})
                .unwrap();
        assert_eq!(seed_rep.newly_hashed_count, 1);
        assert_eq!(seed_rep.corrupted_count, 0);

        // Pass 2: verify healthy file
        let ok_rep =
            verify_drive_integrity(&db, "UUID-COLD-1", "ColdArchive", &mount, true, &cancel, |_| {})
                .unwrap();
        assert_eq!(ok_rep.verified_ok, 1);
        assert_eq!(ok_rep.corrupted_count, 0);

        // Simulate silent bit-rot: flip 1 byte while keeping exact size and mtime!
        fs::write(&file_path, b"PERFECT_DATA_1235").unwrap();
        set_file_mtime(&file_path, FileTime::from_unix_time(1_760_000_000, 0)).unwrap();

        let rot_rep =
            verify_drive_integrity(&db, "UUID-COLD-1", "ColdArchive", &mount, true, &cancel, |_| {})
                .unwrap();
        assert_eq!(rot_rep.corrupted_count, 1);
        assert_eq!(rot_rep.issues[0].status, ScrubStatus::Corrupted);
    }
}
