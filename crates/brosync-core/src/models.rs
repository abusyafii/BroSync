use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Path does not exist: {0}")]
    PathNotFound(String),
    #[error("Path is not a directory: {0}")]
    NotADirectory(String),
    #[error("Source and Destination cannot be the same or nested inside each other")]
    NestedPaths,
    #[error("Protected directory cannot be used as a Mirror deletion target: {0}")]
    ProtectedMirrorTarget(String),
    #[error("Insufficient free space on destination: need {needed} bytes, available {available} bytes")]
    InsufficientSpace { needed: u64, available: u64 },
    #[error("Operation cancelled by user")]
    Cancelled,
    #[error("Invalid ignore pattern '{pattern}': {source}")]
    InvalidIgnorePattern {
        pattern: String,
        #[source]
        source: globset::Error,
    },
    #[error("Post-copy verification failed (BLAKE3 checksum mismatch): {0}")]
    VerificationFailed(String),
    #[error("Database error: {0}")]
    Database(String),
    #[error("Filesystem error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffStatus {
    New,
    Modified,
    Identical,
    DestinationOnly,
    Moved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncMode {
    SafeCopy,
    Mirror,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompareMethod {
    FastMetadata,
    SizeOnly,
    ContentHash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    ExternalDrive,
    AndroidMtp,
    NetworkShare,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SymlinkPolicy {
    #[default]
    Skip,
    Follow,
    Preserve,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleAction {
    #[default]
    RemindOnly,
    AutoRunSafeCopy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncActionKind {
    CopyNew,
    OverwriteModified,
    DeleteDestOnly,
    MoveRenamed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncStage {
    Moving,
    Deleting,
    Copying,
    Verifying,
    Archiving,
    Flushing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanPhase {
    ScanningSource,
    ScanningDestination,
    Hashing,
    DetectingMoves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WarningKind {
    SymlinkSkipped,
    SpecialFileSkipped,
    Unreadable,
    Fat32SizeLimit,
    IllegalChar,
    CaseCollision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanWarning {
    pub kind: WarningKind,
    pub relative_path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffEntry {
    pub relative_path: String,
    pub file_name: String,
    pub status: DiffStatus,
    pub src_size: Option<u64>,
    pub dst_size: Option<u64>,
    pub src_mtime: Option<i64>,
    pub dst_mtime: Option<i64>,
    pub default_selected: bool,
    pub compatibility_issue: Option<String>,
    #[serde(default)]
    pub compatibility_blocking: bool,
    #[serde(default)]
    pub moved_from: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffSummary {
    pub new_count: usize,
    pub new_bytes: u64,
    pub modified_count: usize,
    pub modified_bytes: u64,
    pub identical_count: usize,
    pub identical_bytes: u64,
    pub dest_only_count: usize,
    pub dest_only_bytes: u64,
    #[serde(default)]
    pub moved_count: usize,
    #[serde(default)]
    pub moved_bytes: u64,
    pub transfer_bytes: u64,
    pub required_free_bytes: u64,
    pub scan_duration_ms: u64,
    pub warning_count: usize,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    pub source: String,
    pub destination: String,
    pub mode: SyncMode,
    pub compare_method: CompareMethod,
    pub ignore_patterns: Vec<String>,
    #[serde(default = "default_true")]
    pub detect_moves: bool,
    #[serde(default)]
    pub encrypted_mode: bool,
    #[serde(default)]
    pub respect_ignore_files: bool,
    #[serde(default)]
    pub sync_empty_dirs: bool,
    #[serde(default)]
    pub symlink_policy: SymlinkPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub phase: ScanPhase,
    pub files_scanned: usize,
    pub current_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub scan_id: String,
    pub entries: Vec<DiffEntry>,
    pub summary: DiffSummary,
    pub dest_fs_type: String,
    pub dest_free_bytes: u64,
    pub dest_total_bytes: u64,
    pub source_is_mtp: bool,
    pub dest_is_mtp: bool,
    #[serde(default)]
    pub dest_is_network: bool,
    #[serde(default)]
    pub empty_dirs_to_create: Vec<String>,
    pub warnings: Vec<ScanWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncActionItem {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub expected_src_size: Option<u64>,
    pub expected_src_mtime: Option<i64>,
    #[serde(default)]
    pub move_from_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveRetentionPolicy {
    pub max_versions_per_file: Option<usize>,
    pub max_age_days: Option<u64>,
    pub max_total_bytes: Option<u64>,
}

impl Default for ArchiveRetentionPolicy {
    fn default() -> Self {
        Self {
            max_versions_per_file: Some(5),
            max_age_days: Some(30),
            max_total_bytes: Some(10 * 1024 * 1024 * 1024), // 10 GiB
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub scan_id: String,
    pub source: String,
    pub destination: String,
    pub mode: SyncMode,
    pub use_trash: bool,
    #[serde(default)]
    pub verify_after_copy: bool,
    #[serde(default)]
    pub archive_before_overwrite: bool,
    #[serde(default)]
    pub archive_retention: Option<ArchiveRetentionPolicy>,
    #[serde(default)]
    pub max_bytes_per_sec: Option<u64>,
    #[serde(default)]
    pub parallel_workers: Option<usize>,
    #[serde(default)]
    pub encrypt_passphrase: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub profile_name: Option<String>,
    #[serde(default)]
    pub compare_method: Option<CompareMethod>,
    #[serde(default)]
    pub sync_empty_dirs: bool,
    #[serde(default)]
    pub empty_dirs: Vec<String>,
    #[serde(default)]
    pub symlink_policy: SymlinkPolicy,
    #[serde(default)]
    pub pre_sync_hook: Option<String>,
    #[serde(default)]
    pub post_sync_hook: Option<String>,
    pub actions: Vec<SyncActionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProgressEvent {
    pub stage: SyncStage,
    pub current_file: String,
    pub completed_files: usize,
    pub total_files: usize,
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedItem {
    pub action: SyncActionItem,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionLogOutcome {
    Copied,
    Updated,
    Resumed,
    Moved,
    Deleted,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionLogItem {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub outcome: ActionLogOutcome,
    pub bytes: u64,
    pub verified: bool,
    #[serde(default)]
    pub verified_hash: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub copied_count: usize,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub skipped_count: usize,
    #[serde(default)]
    pub moved_count: usize,
    #[serde(default)]
    pub archived_count: usize,
    #[serde(default)]
    pub encrypted_count: usize,
    #[serde(default)]
    pub resumed_count: usize,
    #[serde(default)]
    pub verified_count: usize,
    #[serde(default)]
    pub empty_dirs_created: usize,
    pub bytes_transferred: u64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub aborted_reason: Option<String>,
    pub failed_items: Vec<FailedItem>,
    #[serde(default)]
    pub action_logs: Vec<ActionLogItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub name: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_removable: bool,
    pub kind: DeviceKind,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub is_rotational: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub fs_type: String,
}

// ============================================================
// Phase 2: Saved Backup Profiles & Sync History
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProfile {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub target_drive_uuid: Option<String>,
    pub target_drive_label: Option<String>,
    pub target_relative_dir: String,
    pub fallback_dest_path: String,
    pub sync_mode: SyncMode,
    pub compare_method: CompareMethod,
    pub ignore_patterns: Vec<String>,
    pub use_trash: bool,
    pub verify_after_copy: bool,
    pub auto_prompt_on_connect: bool,
    pub last_synced_at: Option<i64>,
    #[serde(default)]
    pub archive_before_overwrite: bool,
    #[serde(default = "default_true")]
    pub detect_moves: bool,
    #[serde(default)]
    pub max_bytes_per_sec: Option<u64>,
    #[serde(default)]
    pub auto_sync_interval_hours: Option<u32>,
    #[serde(default)]
    pub schedule_action: ScheduleAction,
    #[serde(default)]
    pub respect_ignore_files: bool,
    #[serde(default)]
    pub sync_empty_dirs: bool,
    #[serde(default)]
    pub symlink_policy: SymlinkPolicy,
    #[serde(default)]
    pub use_keyring: bool,
    #[serde(default)]
    pub pre_sync_hook: Option<String>,
    #[serde(default)]
    pub post_sync_hook: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedProfile {
    pub profile: BackupProfile,
    pub resolved_dest_path: String,
    pub drive_online: bool,
    pub matched_drive_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryEntry {
    pub id: String,
    pub timestamp: i64,
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub source: String,
    pub destination: String,
    pub mode: SyncMode,
    pub compare_method: CompareMethod,
    pub verify_after_copy: bool,
    pub report: SyncReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotplugProfileNotification {
    pub profile_id: String,
    pub profile_name: String,
    pub drive_name: String,
    pub resolved_dest_path: String,
    pub pending_files: usize,
    pub pending_bytes: u64,
}

// ============================================================
// Phase 3: Archive Versioning & Offline Drive Catalog (SQLite)
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedVersion {
    pub snapshot_id: String,
    pub relative_path: String,
    pub file_name: String,
    pub archive_file_path: String,
    pub size_bytes: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDriveRecord {
    pub uuid: String,
    pub label: String,
    pub serial: Option<String>,
    pub fs_type: String,
    pub total_bytes: u64,
    pub last_free_bytes: u64,
    pub last_seen_at: i64,
    pub file_count: usize,
    pub indexed_bytes: u64,
    pub is_online: bool,
    pub current_mount_point: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSearchHit {
    pub drive_uuid: String,
    pub drive_label: String,
    pub drive_online: bool,
    pub root_subpath: String,
    pub relative_path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub mtime: i64,
    pub indexed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrossDriveDuplicateGroup {
    pub file_name: String,
    pub size_bytes: u64,
    pub locations: Vec<CatalogSearchHit>,
}

// ============================================================
// Post-v1.0: Eject, Ignore Presets, Bit-Rot Audit & Preview
// ============================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EjectResult {
    pub unmounted: bool,
    pub powered_off: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnorePreset {
    pub id: String,
    pub label: String,
    pub description: String,
    pub patterns: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScrubStatus {
    Ok,
    Corrupted,
    Modified,
    Missing,
    Unreadable,
    Unhashed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrubIssue {
    pub relative_path: String,
    pub status: ScrubStatus,
    pub expected_hash: Option<String>,
    pub actual_hash: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrubProgressEvent {
    pub checked_files: usize,
    pub total_files: usize,
    pub current_file: String,
    pub corrupted_so_far: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveScrubReport {
    pub drive_uuid: String,
    pub drive_label: String,
    pub total_entries: usize,
    pub verified_ok: usize,
    pub corrupted_count: usize,
    pub modified_count: usize,
    pub missing_count: usize,
    pub unhashed_count: usize,
    pub newly_hashed_count: usize,
    pub unreadable_count: usize,
    pub bytes_verified: u64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub issues: Vec<ScrubIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffPreviewLine {
    pub kind: String, // "same" | "added" | "removed"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreviewResult {
    pub kind: String, // "text" | "image" | "binary"
    pub src_size: Option<u64>,
    pub dst_size: Option<u64>,
    pub src_mtime: Option<i64>,
    pub dst_mtime: Option<i64>,
    pub diff_lines: Vec<DiffPreviewLine>,
    pub src_image_data_url: Option<String>,
    pub dst_image_data_url: Option<String>,
    pub note: Option<String>,
}
