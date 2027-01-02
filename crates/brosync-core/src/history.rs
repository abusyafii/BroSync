use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::{CoreError, SyncHistoryEntry};

const MAX_HISTORY_ENTRIES: usize = 200;

pub fn default_data_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("brosync");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("brosync");
    }
    PathBuf::from(".brosync-data")
}

pub fn default_history_path() -> PathBuf {
    default_data_dir().join("history.json")
}

pub fn default_logs_dir() -> PathBuf {
    default_data_dir().join("logs")
}

pub fn generate_history_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("run-{ms}")
}

pub fn load_history(path: &Path) -> Result<Vec<SyncHistoryEntry>, CoreError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let entries: Vec<SyncHistoryEntry> = serde_json::from_str(&raw)
        .map_err(|e| CoreError::Other(format!("Failed to parse history.json: {e}")))?;
    Ok(entries)
}

pub fn save_history(path: &Path, entries: &[SyncHistoryEntry]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(entries)
        .map_err(|e| CoreError::Other(format!("Failed to serialize history: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn append_history(path: &Path, entry: SyncHistoryEntry) -> Result<SyncHistoryEntry, CoreError> {
    let mut entries = load_history(path).unwrap_or_default();
    entries.insert(0, entry.clone());
    if entries.len() > MAX_HISTORY_ENTRIES {
        entries.truncate(MAX_HISTORY_ENTRIES);
    }
    save_history(path, &entries)?;
    Ok(entry)
}

pub fn clear_history(path: &Path) -> Result<(), CoreError> {
    save_history(path, &[])
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

pub fn export_history_entry_json(entry: &SyncHistoryEntry) -> Result<String, CoreError> {
    serde_json::to_string_pretty(entry)
        .map_err(|e| CoreError::Other(format!("JSON export failed: {e}")))
}

pub fn export_history_entry_csv(entry: &SyncHistoryEntry) -> String {
    let mut out = String::from("relative_path,action,outcome,bytes,verified,error\n");
    for log in &entry.report.action_logs {
        let err = log.error.as_deref().unwrap_or("");
        out.push_str(&format!(
            "{},{:?},{:?},{},{},{}\n",
            csv_escape(&log.relative_path),
            log.action,
            log.outcome,
            log.bytes,
            log.verified,
            csv_escape(err),
        ));
    }
    out
}

pub fn export_history_entry_txt(entry: &SyncHistoryEntry) -> String {
    let mut out = String::new();
    out.push_str("============================================================\n");
    out.push_str("BroSync Backup Report\n");
    out.push_str("============================================================\n");
    out.push_str(&format!("Run ID       : {}\n", entry.id));
    out.push_str(&format!("Timestamp    : {} (unix)\n", entry.timestamp));
    if let Some(name) = &entry.profile_name {
        out.push_str(&format!("Profile      : {name}\n"));
    }
    out.push_str(&format!("Source       : {}\n", entry.source));
    out.push_str(&format!("Destination  : {}\n", entry.destination));
    out.push_str(&format!("Mode         : {:?}\n", entry.mode));
    out.push_str(&format!("Compare      : {:?}\n", entry.compare_method));
    out.push_str(&format!("Verify Copy  : {}\n", entry.verify_after_copy));
    out.push_str("------------------------------------------------------------\n");
    out.push_str(&format!(
        "Copied: {} | Updated: {} | Moved: {} | Archived: {} | Encrypted: {} | Resumed: {} | Verified: {} | Deleted: {} | Skipped: {} | Failed: {}\n",
        entry.report.copied_count,
        entry.report.updated_count,
        entry.report.moved_count,
        entry.report.archived_count,
        entry.report.encrypted_count,
        entry.report.resumed_count,
        entry.report.verified_count,
        entry.report.deleted_count,
        entry.report.skipped_count,
        entry.report.failed_items.len()
    ));
    out.push_str(&format!(
        "Transferred  : {} bytes in {} ms\n",
        entry.report.bytes_transferred, entry.report.duration_ms
    ));
    if entry.report.cancelled {
        out.push_str("Status       : CANCELLED\n");
    } else if let Some(reason) = &entry.report.aborted_reason {
        out.push_str(&format!("Status       : ABORTED ({reason})\n"));
    } else {
        out.push_str("Status       : COMPLETED\n");
    }
    out.push_str("------------------------------------------------------------\n");
    for log in &entry.report.action_logs {
        let verified_tag = if log.verified { " [verified]" } else { "" };
        if let Some(err) = &log.error {
            out.push_str(&format!(
                "[{:?}] {} ({} B){} — ERROR: {}\n",
                log.outcome, log.relative_path, log.bytes, verified_tag, err
            ));
        } else {
            out.push_str(&format!(
                "[{:?}] {} ({} B){}\n",
                log.outcome, log.relative_path, log.bytes, verified_tag
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ActionLogItem, ActionLogOutcome, CompareMethod, SyncActionKind, SyncMode, SyncReport,
    };
    use tempfile::tempdir;

    #[test]
    fn appends_loads_and_exports_history_formats() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("history.json");

        let entry = SyncHistoryEntry {
            id: "run-1".to_string(),
            timestamp: 1_760_000_000,
            profile_id: Some("prof-1".to_string()),
            profile_name: Some("Photos".to_string()),
            source: "/home/user/Photos".to_string(),
            destination: "/media/WD/Photos".to_string(),
            mode: SyncMode::SafeCopy,
            compare_method: CompareMethod::FastMetadata,
            verify_after_copy: true,
            report: SyncReport {
                copied_count: 1,
                verified_count: 1,
                bytes_transferred: 1024,
                duration_ms: 42,
                action_logs: vec![ActionLogItem {
                    relative_path: "trip, 2026/a.jpg".to_string(),
                    action: SyncActionKind::CopyNew,
                    outcome: ActionLogOutcome::Copied,
                    bytes: 1024,
                    verified: true,
                    verified_hash: None,
                    error: None,
                }],
                ..Default::default()
            },
        };

        append_history(&path, entry.clone()).unwrap();
        let loaded = load_history(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "run-1");

        let csv = export_history_entry_csv(&entry);
        assert!(csv.contains("\"trip, 2026/a.jpg\",CopyNew,Copied,1024,true,"));

        let txt = export_history_entry_txt(&entry);
        assert!(txt.contains("BroSync Backup Report"));
        assert!(txt.contains("[Copied] trip, 2026/a.jpg (1024 B) [verified]"));

        let json = export_history_entry_json(&entry).unwrap();
        assert!(json.contains("\"profileName\": \"Photos\""));
    }
}
