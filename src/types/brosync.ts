export type DiffStatus = "new" | "modified" | "identical" | "destinationOnly";

export type SyncMode = "safeCopy" | "mirror";

export type CompareMethod = "fastMetadata" | "sizeOnly" | "contentHash";

export type DeviceKind = "externalDrive" | "androidMtp";

export type SyncActionKind = "copyNew" | "overwriteModified" | "deleteDestOnly";

export type SyncStage = "deleting" | "copying" | "flushing";

export type ScanPhase = "scanningSource" | "scanningDestination" | "hashing";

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
  warnings: ScanWarning[];
}

export interface SyncActionItem {
  relativePath: string;
  action: SyncActionKind;
  expectedSrcSize: number | null;
  expectedSrcMtime: number | null;
}

export interface SyncRequest {
  scanId: string;
  source: string;
  destination: string;
  mode: SyncMode;
  useTrash: boolean;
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

export interface SyncReport {
  copiedCount: number;
  updatedCount: number;
  deletedCount: number;
  skippedCount: number;
  bytesTransferred: number;
  durationMs: number;
  cancelled: boolean;
  abortedReason: string | null;
  failedItems: FailedItem[];
}

export interface DriveInfo {
  name: string;
  mountPoint: string;
  fsType: string;
  totalBytes: number;
  freeBytes: number;
  isRemovable: boolean;
  kind: DeviceKind;
}

export interface DiskSpace {
  totalBytes: number;
  freeBytes: number;
  fsType: string;
}
