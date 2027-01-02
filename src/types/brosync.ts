export type DiffStatus = "new" | "modified" | "identical" | "destinationOnly" | "moved";

export type SyncMode = "safeCopy" | "mirror";

export type CompareMethod = "fastMetadata" | "sizeOnly" | "contentHash";

export type DeviceKind = "externalDrive" | "androidMtp" | "networkShare";

export type SymlinkPolicy = "skip" | "follow" | "preserve";

export type ScheduleAction = "remindOnly" | "autoRunSafeCopy";

export type SyncActionKind = "copyNew" | "overwriteModified" | "deleteDestOnly" | "moveRenamed";

export type SyncStage =
  | "moving"
  | "deleting"
  | "copying"
  | "verifying"
  | "archiving"
  | "flushing"
  | "paused";

export type ScanPhase = "scanningSource" | "scanningDestination" | "hashing" | "detectingMoves";

export type WarningKind =
  | "symlinkSkipped"
  | "specialFileSkipped"
  | "unreadable"
  | "fat32SizeLimit"
  | "illegalChar"
  | "caseCollision";

export interface ScanWarning {
  kind: WarningKind;
  relativePath: string;
  message: string;
}

export interface DiffEntry {
  relativePath: string;
  fileName: string;
  status: DiffStatus;
  srcSize: number | null;
  dstSize: number | null;
  srcMtime: number | null;
  dstMtime: number | null;
  defaultSelected: boolean;
  compatibilityIssue: string | null;
  compatibilityBlocking: boolean;
  movedFrom: string | null;
}

export interface DiffSummary {
  newCount: number;
  newBytes: number;
  modifiedCount: number;
  modifiedBytes: number;
  identicalCount: number;
  identicalBytes: number;
  destOnlyCount: number;
  destOnlyBytes: number;
  movedCount: number;
  movedBytes: number;
  transferBytes: number;
  requiredFreeBytes: number;
  scanDurationMs: number;
  warningCount: number;
}

export interface ScanRequest {
  source: string;
  destination: string;
  mode: SyncMode;
  compareMethod: CompareMethod;
  ignorePatterns: string[];
  detectMoves: boolean;
  encryptedMode: boolean;
  respectIgnoreFiles: boolean;
  syncEmptyDirs: boolean;
  symlinkPolicy: SymlinkPolicy;
}

export interface ScanProgressEvent {
  phase: ScanPhase;
  filesScanned: number;
  currentPath: string;
}

export interface ScanResult {
  scanId: string;
  entries: DiffEntry[];
  summary: DiffSummary;
  destFsType: string;
  destFreeBytes: number;
  destTotalBytes: number;
  sourceIsMtp: boolean;
  destIsMtp: boolean;
  destIsNetwork: boolean;
  emptyDirsToCreate: string[];
  warnings: ScanWarning[];
}

export interface SyncActionItem {
  relativePath: string;
  action: SyncActionKind;
  expectedSrcSize: number | null;
  expectedSrcMtime: number | null;
  moveFromPath?: string | null;
}

export interface ArchiveRetentionPolicy {
  maxVersionsPerFile: number | null;
  maxAgeDays: number | null;
  maxTotalBytes: number | null;
}

export interface SyncRequest {
  scanId: string;
  source: string;
  destination: string;
  mode: SyncMode;
  useTrash: boolean;
  verifyAfterCopy: boolean;
  archiveBeforeOverwrite: boolean;
  archiveRetention?: ArchiveRetentionPolicy;
  maxBytesPerSec?: number | null;
  parallelWorkers?: number | null;
  encryptPassphrase?: string | null;
  profileId?: string | null;
  profileName?: string | null;
  compareMethod?: CompareMethod;
  syncEmptyDirs?: boolean;
  emptyDirs?: string[];
  symlinkPolicy?: SymlinkPolicy;
  preSyncHook?: string | null;
  postSyncHook?: string | null;
  actions: SyncActionItem[];
}

export interface SyncProgressEvent {
  stage: SyncStage;
  currentFile: string;
  completedFiles: number;
  totalFiles: number;
  bytesTransferred: number;
  totalBytes: number;
  speedBytesPerSec: number;
}

export interface FailedItem {
  action: SyncActionItem;
  error: string;
}

export type ActionLogOutcome =
  | "copied"
  | "updated"
  | "resumed"
  | "moved"
  | "deleted"
  | "skipped"
  | "failed";

export interface ActionLogItem {
  relativePath: string;
  action: SyncActionKind;
  outcome: ActionLogOutcome;
  bytes: number;
  verified: boolean;
  error: string | null;
}

export interface SyncReport {
  copiedCount: number;
  updatedCount: number;
  deletedCount: number;
  skippedCount: number;
  movedCount: number;
  archivedCount: number;
  encryptedCount: number;
  resumedCount: number;
  verifiedCount: number;
  emptyDirsCreated: number;
  bytesTransferred: number;
  durationMs: number;
  cancelled: boolean;
  abortedReason: string | null;
  failedItems: FailedItem[];
  actionLogs: ActionLogItem[];
}

export interface DriveInfo {
  name: string;
  mountPoint: string;
  fsType: string;
  totalBytes: number;
  freeBytes: number;
  isRemovable: boolean;
  kind: DeviceKind;
  uuid: string | null;
  serial: string | null;
  isRotational: boolean | null;
}

export interface DiskSpace {
  totalBytes: number;
  freeBytes: number;
  fsType: string;
}

export interface BackupProfile {
  id: string;
  name: string;
  sourcePath: string;
  targetDriveUuid: string | null;
  targetDriveLabel: string | null;
  targetRelativeDir: string;
  fallbackDestPath: string;
  syncMode: SyncMode;
  compareMethod: CompareMethod;
  ignorePatterns: string[];
  useTrash: boolean;
  verifyAfterCopy: boolean;
  autoPromptOnConnect: boolean;
  lastSyncedAt: number | null;
  archiveBeforeOverwrite: boolean;
  detectMoves: boolean;
  maxBytesPerSec: number | null;
  autoSyncIntervalHours: number | null;
  scheduleAction: ScheduleAction;
  respectIgnoreFiles: boolean;
  syncEmptyDirs: boolean;
  symlinkPolicy: SymlinkPolicy;
  useKeyring: boolean;
  preSyncHook: string | null;
  postSyncHook: string | null;
}

export interface ResolvedProfile {
  profile: BackupProfile;
  resolvedDestPath: string;
  driveOnline: boolean;
  matchedDriveName: string | null;
}

export interface SyncHistoryEntry {
  id: string;
  timestamp: number;
  profileId: string | null;
  profileName: string | null;
  source: string;
  destination: string;
  mode: SyncMode;
  compareMethod: CompareMethod;
  verifyAfterCopy: boolean;
  report: SyncReport;
}

export interface HotplugProfileNotification {
  profileId: string;
  profileName: string;
  driveName: string;
  resolvedDestPath: string;
  pendingFiles: number;
  pendingBytes: number;
}

// Phase 3 types
export interface ArchivedVersion {
  snapshotId: string;
  relativePath: string;
  fileName: string;
  archiveFilePath: string;
  sizeBytes: number;
  mtime: number;
}

export interface CatalogDriveRecord {
  uuid: string;
  label: string;
  serial: string | null;
  fsType: string;
  totalBytes: number;
  lastFreeBytes: number;
  lastSeenAt: number;
  fileCount: number;
  indexedBytes: number;
  isOnline: boolean;
  currentMountPoint: string | null;
}

export interface CatalogSearchHit {
  driveUuid: string;
  driveLabel: string;
  driveOnline: boolean;
  rootSubpath: string;
  relativePath: string;
  fileName: string;
  sizeBytes: number;
  mtime: number;
  indexedAt: number;
}

export interface CrossDriveDuplicateGroup {
  fileName: string;
  sizeBytes: number;
  locations: CatalogSearchHit[];
}

// Post-v1.0 types
export interface EjectResult {
  unmounted: boolean;
  poweredOff: boolean;
  message: string;
}

export interface IgnorePreset {
  id: string;
  label: string;
  description: string;
  patterns: string[];
}

export type ScrubStatus =
  | "ok"
  | "corrupted"
  | "modified"
  | "missing"
  | "unreadable"
  | "unhashed";

export interface ScrubIssue {
  relativePath: string;
  status: ScrubStatus;
  expectedHash: string | null;
  actualHash: string | null;
  message: string;
}

export interface ScrubProgressEvent {
  checkedFiles: number;
  totalFiles: number;
  currentFile: string;
  corruptedSoFar: number;
}

export interface DriveScrubReport {
  driveUuid: string;
  driveLabel: string;
  totalEntries: number;
  verifiedOk: number;
  corruptedCount: number;
  modifiedCount: number;
  missingCount: number;
  unhashedCount: number;
  newlyHashedCount: number;
  unreadableCount: number;
  bytesVerified: number;
  durationMs: number;
  cancelled: boolean;
  issues: ScrubIssue[];
}

export interface DiffPreviewLine {
  kind: "same" | "added" | "removed";
  text: string;
}

export interface FilePreviewResult {
  kind: "text" | "image" | "binary";
  srcSize: number | null;
  dstSize: number | null;
  srcMtime: number | null;
  dstMtime: number | null;
  diffLines: DiffPreviewLine[];
  srcImageDataUrl: string | null;
  dstImageDataUrl: string | null;
  note: string | null;
}

export type TreeSortField = "name" | "status" | "size" | "modified";
export type TreeSortDir = "asc" | "desc";
