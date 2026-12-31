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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncActionKind {
    CopyNew,
    OverwriteModified,
    DeleteDestOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncStage {
    Deleting,
    Copying,
    Flushing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanPhase {
    ScanningSource,
    ScanningDestination,
    Hashing,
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
    pub transfer_bytes: u64,
    pub required_free_bytes: u64,
    pub scan_duration_ms: u64,
    pub warning_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    pub source: String,
    pub destination: String,
    pub mode: SyncMode,
    pub compare_method: CompareMethod,
    pub ignore_patterns: Vec<String>,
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
    pub warnings: Vec<ScanWarning>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncActionItem {
    pub relative_path: String,
    pub action: SyncActionKind,
    pub expected_src_size: Option<u64>,
    pub expected_src_mtime: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub scan_id: String,
    pub source: String,
    pub destination: String,
    pub mode: SyncMode,
    pub use_trash: bool,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub copied_count: usize,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub skipped_count: usize,
    pub bytes_transferred: u64,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub aborted_reason: Option<String>,
    pub failed_items: Vec<FailedItem>,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub fs_type: String,
}
