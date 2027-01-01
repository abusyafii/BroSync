use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};

use crate::history::default_data_dir;
use crate::models::{
    CatalogDriveRecord, CatalogSearchHit, CoreError, CrossDriveDuplicateGroup, DriveInfo,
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
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)
                ",
            )
            .map_err(|e| CoreError::Database(e.to_string()))?;

        for f in files {
            stmt.execute(params![
                uuid,
                normalized_root,
                f.relative_path,
                f.file_name,
                f.size as i64,
                f.mtime,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeviceKind;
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

    #[test]
    fn indexes_searches_fts5_and_finds_cross_drive_duplicates() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("brosync.db");

        let d1 = mock_drive("UUID-WD-1", "WD_Passport_2TB");
        let d2 = mock_drive("UUID-SG-2", "Seagate_4TB");

        let files1 = vec![
            ScannedFile {
                relative_path: "Clients/Client_Final_Render.mov".to_string(),
                file_name: "Client_Final_Render.mov".to_string(),
                size: 500_000_000,
                mtime: 1_760_000_000,
            },
            ScannedFile {
                relative_path: "Docs/invoice_2026.pdf".to_string(),
                file_name: "invoice_2026.pdf".to_string(),
                size: 120_000,
                mtime: 1_760_000_100,
            },
        ];
        let files2 = vec![ScannedFile {
            relative_path: "Archive/Client_Final_Render.mov".to_string(),
            file_name: "Client_Final_Render.mov".to_string(),
            size: 500_000_000,
            mtime: 1_760_000_000,
        }];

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
            &[ScannedFile {
                relative_path: "beach.jpg".to_string(),
                file_name: "beach.jpg".to_string(),
                size: 2048,
                mtime: 1_760_000_000,
            }],
        )
        .unwrap();

        // Later: user indexes the full root mount of the same drive
        index_drive_snapshot(
            &db,
            &d1,
            "",
            &[ScannedFile {
                relative_path: "Photos/beach.jpg".to_string(),
                file_name: "beach.jpg".to_string(),
                size: 2048,
                mtime: 1_760_000_000,
            }],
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
            &[ScannedFile {
                relative_path: "beach.jpg".to_string(),
                file_name: "beach.jpg".to_string(),
                size: 2048,
                mtime: 1_760_000_000,
            }],
        )
        .unwrap();
        let hits2 = search_catalog(&db, "beach.jpg", None, &[], 20).unwrap();
        assert_eq!(hits2.len(), 1);
    }
}
