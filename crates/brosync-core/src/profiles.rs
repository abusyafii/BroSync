use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::{BackupProfile, CoreError, DriveInfo, ResolvedProfile};

pub fn default_config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("brosync");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("brosync");
    }
    PathBuf::from(".brosync-config")
}

pub fn default_profiles_path() -> PathBuf {
    default_config_dir().join("profiles.json")
}

pub fn generate_profile_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("prof-{ms}")
}

pub fn load_profiles(path: &Path) -> Result<Vec<BackupProfile>, CoreError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    let profiles: Vec<BackupProfile> = serde_json::from_str(&raw)
        .map_err(|e| CoreError::Other(format!("Failed to parse profiles.json: {e}")))?;
    Ok(profiles)
}

pub fn save_profiles(path: &Path, profiles: &[BackupProfile]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(profiles)
        .map_err(|e| CoreError::Other(format!("Failed to serialize profiles: {e}")))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn upsert_profile(path: &Path, mut profile: BackupProfile) -> Result<BackupProfile, CoreError> {
    if profile.id.trim().is_empty() {
        profile.id = generate_profile_id();
    }
    let mut profiles = load_profiles(path)?;
    if let Some(existing) = profiles.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile.clone();
    } else {
        profiles.push(profile.clone());
    }
    save_profiles(path, &profiles)?;
    Ok(profile)
}

pub fn delete_profile(path: &Path, id: &str) -> Result<bool, CoreError> {
    let mut profiles = load_profiles(path)?;
    let before = profiles.len();
    profiles.retain(|p| p.id != id);
    let removed = profiles.len() < before;
    if removed {
        save_profiles(path, &profiles)?;
    }
    Ok(removed)
}

pub fn mark_profile_synced(path: &Path, id: &str, unix_secs: i64) -> Result<(), CoreError> {
    let mut profiles = load_profiles(path)?;
    if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
        p.last_synced_at = Some(unix_secs);
        save_profiles(path, &profiles)?;
    }
    Ok(())
}

/// Resolve a saved profile's destination dynamically using live mounted drives (by stable partition UUID).
pub fn resolve_profile(profile: &BackupProfile, drives: &[DriveInfo]) -> ResolvedProfile {
    if let Some(target_uuid) = profile.target_drive_uuid.as_deref() {
        if let Some(drive) = drives
            .iter()
            .find(|d| d.uuid.as_deref() == Some(target_uuid))
        {
            let trimmed_rel = profile.target_relative_dir.trim_matches('/');
            let resolved_dest_path = if trimmed_rel.is_empty() {
                drive.mount_point.clone()
            } else {
                Path::new(&drive.mount_point)
                    .join(trimmed_rel)
                    .to_string_lossy()
                    .into_owned()
            };
            return ResolvedProfile {
                profile: profile.clone(),
                resolved_dest_path,
                drive_online: true,
                matched_drive_name: Some(drive.name.clone()),
            };
        }
        return ResolvedProfile {
            profile: profile.clone(),
            resolved_dest_path: profile.fallback_dest_path.clone(),
            drive_online: false,
            matched_drive_name: None,
        };
    }

    let exists = !profile.fallback_dest_path.is_empty()
        && Path::new(&profile.fallback_dest_path).exists();
    ResolvedProfile {
        profile: profile.clone(),
        resolved_dest_path: profile.fallback_dest_path.clone(),
        drive_online: exists,
        matched_drive_name: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CompareMethod, DeviceKind, SyncMode};
    use tempfile::tempdir;

    fn sample_profile() -> BackupProfile {
        BackupProfile {
            id: "prof-1".to_string(),
            name: "Work Projects -> WD 2TB".to_string(),
            source_path: "/home/user/Projects".to_string(),
            target_drive_uuid: Some("UUID-WD-2TB".to_string()),
            target_drive_label: Some("WD_2TB".to_string()),
            target_relative_dir: "Backups/Projects".to_string(),
            fallback_dest_path: "/media/user/WD_2TB/Backups/Projects".to_string(),
            sync_mode: SyncMode::SafeCopy,
            compare_method: CompareMethod::FastMetadata,
            ignore_patterns: vec!["*.log".to_string()],
            use_trash: true,
            verify_after_copy: true,
            auto_prompt_on_connect: true,
            last_synced_at: None,
            archive_before_overwrite: false,
            detect_moves: true,
            max_bytes_per_sec: None,
            auto_sync_interval_hours: None,
            schedule_action: crate::models::ScheduleAction::RemindOnly,
            respect_ignore_files: false,
            sync_empty_dirs: false,
            symlink_policy: crate::models::SymlinkPolicy::Skip,
            use_keyring: false,
            pre_sync_hook: None,
            post_sync_hook: None,
        }
    }

    #[test]
    fn crud_profiles_round_trip() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("profiles.json");

        let saved = upsert_profile(&path, sample_profile()).unwrap();
        assert_eq!(saved.id, "prof-1");

        let list = load_profiles(&path).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Work Projects -> WD 2TB");

        mark_profile_synced(&path, "prof-1", 1_750_000_000).unwrap();
        let list2 = load_profiles(&path).unwrap();
        assert_eq!(list2[0].last_synced_at, Some(1_750_000_000));

        assert!(delete_profile(&path, "prof-1").unwrap());
        assert!(load_profiles(&path).unwrap().is_empty());
    }

    #[test]
    fn resolves_destination_dynamically_when_mount_path_changes() {
        let profile = sample_profile();
        let drives = vec![DriveInfo {
            name: "WD_2TB_1".to_string(),
            mount_point: "/run/media/user/WD_2TB_1".to_string(),
            fs_type: "exfat".to_string(),
            total_bytes: 2_000_000_000_000,
            free_bytes: 900_000_000_000,
            is_removable: true,
            kind: DeviceKind::ExternalDrive,
            uuid: Some("UUID-WD-2TB".to_string()),
            serial: None,
            is_rotational: Some(true),
        }];

        let resolved = resolve_profile(&profile, &drives);
        assert!(resolved.drive_online);
        assert_eq!(
            resolved.resolved_dest_path,
            "/run/media/user/WD_2TB_1/Backups/Projects"
        );
        assert_eq!(resolved.matched_drive_name.as_deref(), Some("WD_2TB_1"));

        let offline = resolve_profile(&profile, &[]);
        assert!(!offline.drive_online);
        assert_eq!(
            offline.resolved_dest_path,
            "/media/user/WD_2TB/Backups/Projects"
        );
    }
}
