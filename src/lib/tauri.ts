import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  ArchivedVersion,
  BackupProfile,
  CatalogDriveRecord,
  CatalogSearchHit,
  CrossDriveDuplicateGroup,
  DiskSpace,
  DriveInfo,
  DriveScrubReport,
  EjectResult,
  FilePreviewResult,
  HotplugProfileNotification,
  IgnorePreset,
  ResolvedProfile,
  ScanProgressEvent,
  ScanRequest,
  ScanResult,
  ScrubProgressEvent,
  SyncHistoryEntry,
  SyncProgressEvent,
  SyncReport,
  SyncRequest,
} from "../types/brosync";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function pickFolder(title: string, defaultPath?: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    directory: true,
    multiple: false,
    title,
    defaultPath: defaultPath || undefined,
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickExportPath(
  defaultFileName: string,
  ext: "json" | "csv" | "txt",
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await save({
    title: `Export Backup Report (.${ext})`,
    defaultPath: defaultFileName,
    filters: [{ name: `${ext.toUpperCase()} Report`, extensions: [ext] }],
  });
  return typeof selected === "string" ? selected : null;
}

export async function listMountedDrives(): Promise<DriveInfo[]> {
  if (!isTauriRuntime()) return [];
  return invoke<DriveInfo[]>("list_mounted_drives");
}

export async function getDiskSpace(path: string): Promise<DiskSpace> {
  return invoke<DiskSpace>("get_disk_space", { path });
}

export async function safeEjectDrive(mountPoint: string): Promise<EjectResult> {
  return invoke<EjectResult>("safe_eject_drive", { mountPoint });
}

export async function getDefaultIgnorePatterns(): Promise<string[]> {
  if (!isTauriRuntime()) {
    return [
      ".git",
      "node_modules",
      ".DS_Store",
      "Thumbs.db",
      ".Trash-*",
      "$RECYCLE.BIN",
      ".brosync.*.tmp",
      ".brosync.*.part",
      ".brosync.*.resume.json",
      ".brosync.vault.check",
      "BroSync Archive",
    ];
  }
  return invoke<string[]>("get_default_ignore_patterns");
}

export async function getIgnorePresets(): Promise<IgnorePreset[]> {
  if (!isTauriRuntime()) return [];
  return invoke<IgnorePreset[]>("get_ignore_presets");
}

export async function getLogsPath(): Promise<string> {
  if (!isTauriRuntime()) return "~/.local/share/brosync/logs/brosync.log";
  return invoke<string>("get_logs_path");
}

export async function setAppRuntimePrefs(
  closeToTray: boolean,
  preventSleep: boolean,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_app_runtime_prefs", { closeToTray, preventSleep });
}

export async function getAutostartEnabled(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("get_autostart_enabled");
}

export async function setAutostartEnabled(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("set_autostart_enabled", { enabled });
}

export async function scanAndDiff(
  request: ScanRequest,
  onProgress: (event: ScanProgressEvent) => void,
): Promise<ScanResult> {
  const channel = new Channel<ScanProgressEvent>();
  channel.onmessage = onProgress;
  return invoke<ScanResult>("scan_and_diff", {
    request,
    onProgress: channel,
  });
}

export async function executeSync(
  request: SyncRequest,
  onProgress: (event: SyncProgressEvent) => void,
): Promise<SyncReport> {
  const channel = new Channel<SyncProgressEvent>();
  channel.onmessage = onProgress;
  return invoke<SyncReport>("execute_sync", {
    request,
    onProgress: channel,
  });
}

export async function pauseOperation(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("pause_operation");
}

export async function resumeOperation(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("resume_operation");
}

export async function cancelOperation(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("cancel_operation");
}

export async function revealInFileManager(path: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("reveal_in_file_manager", { path });
}

export async function previewDiffFile(
  sourceRoot: string,
  destRoot: string,
  relativePath: string,
): Promise<FilePreviewResult> {
  return invoke<FilePreviewResult>("preview_diff_file", {
    sourceRoot,
    destRoot,
    relativePath,
  });
}

// Phase 2: Profiles & History
export async function listProfiles(): Promise<ResolvedProfile[]> {
  if (!isTauriRuntime()) return [];
  return invoke<ResolvedProfile[]>("list_profiles");
}

export async function saveProfile(profile: BackupProfile): Promise<ResolvedProfile> {
  return invoke<ResolvedProfile>("save_profile", { profile });
}

export async function deleteProfile(id: string): Promise<boolean> {
  return invoke<boolean>("delete_profile", { id });
}

export async function listHistory(): Promise<SyncHistoryEntry[]> {
  if (!isTauriRuntime()) return [];
  return invoke<SyncHistoryEntry[]>("list_history");
}

export async function clearHistory(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("clear_history");
}

export async function exportHistoryReport(
  entryId: string,
  format: "json" | "csv" | "txt",
  targetPath: string,
): Promise<void> {
  await invoke("export_history_report", {
    entryId,
    format,
    targetPath,
  });
}

export async function onDrivesChanged(
  handler: (drives: DriveInfo[]) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<DriveInfo[]>("brosync://drives-changed", (event) => {
    handler(event.payload);
  });
}

export async function onProfileDriveConnected(
  handler: (notification: HotplugProfileNotification) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<HotplugProfileNotification>("brosync://profile-drive-connected", (event) => {
    handler(event.payload);
  });
}

export async function onAutoSyncFinished(handler: (profileId: string) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<string>("brosync://auto-sync-finished", (event) => {
    handler(event.payload);
  });
}

export async function onTrayOpenProfile(handler: (profileId: string) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<string>("brosync://tray-open-profile", (event) => {
    handler(event.payload);
  });
}

export async function onNativeFileDrop(
  handler: (paths: string[], position: { x: number; y: number }) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type === "drop" && event.payload.paths.length > 0) {
      handler(event.payload.paths, event.payload.position);
    }
  });
}

// Phase 3: Archive Versioning, Offline Drive Catalog & Bit-Rot Audit
export async function listArchivedVersions(destination: string): Promise<ArchivedVersion[]> {
  if (!isTauriRuntime() || !destination.trim()) return [];
  return invoke<ArchivedVersion[]>("list_archived_versions", { destination });
}

export async function restoreArchivedVersion(
  archiveFilePath: string,
  targetRoot: string,
  relativePath: string,
): Promise<string> {
  return invoke<string>("restore_archived_version", {
    archiveFilePath,
    targetRoot,
    relativePath,
  });
}

export async function listCatalogDrives(): Promise<CatalogDriveRecord[]> {
  if (!isTauriRuntime()) return [];
  return invoke<CatalogDriveRecord[]>("list_catalog_drives");
}

export async function indexDriveNow(mountPoint: string): Promise<number> {
  return invoke<number>("index_drive_now", { mountPoint });
}

export async function verifyDriveIntegrity(
  driveUuid: string,
  driveLabel: string,
  mountPoint: string,
  seedMissingHashes: boolean,
  onProgress: (evt: ScrubProgressEvent) => void,
): Promise<DriveScrubReport> {
  const channel = new Channel<ScrubProgressEvent>();
  channel.onmessage = onProgress;
  return invoke<DriveScrubReport>("verify_drive_integrity", {
    driveUuid,
    driveLabel,
    mountPoint,
    seedMissingHashes,
    onProgress: channel,
  });
}

export async function exportScrubReport(
  report: DriveScrubReport,
  format: "json" | "txt",
  targetPath: string,
): Promise<void> {
  await invoke("export_scrub_report", { report, format, targetPath });
}

export async function searchCatalog(
  query: string,
  driveUuid?: string | null,
): Promise<CatalogSearchHit[]> {
  if (!isTauriRuntime()) return [];
  return invoke<CatalogSearchHit[]>("search_catalog", {
    query,
    driveUuid: driveUuid || null,
  });
}

export async function findCrossDriveDuplicates(
  minSizeBytes?: number,
): Promise<CrossDriveDuplicateGroup[]> {
  if (!isTauriRuntime()) return [];
  return invoke<CrossDriveDuplicateGroup[]>("find_cross_drive_duplicates", {
    minSizeBytes: minSizeBytes ?? 1024 * 1024,
  });
}

export async function removeCatalogDrive(driveUuid: string): Promise<boolean> {
  return invoke<boolean>("remove_catalog_drive", { driveUuid });
}

// Phase 4 & v1.3: Vault Decryption & OS Keyring
export async function decryptVaultPath(
  inputPath: string,
  outputDir: string,
  passphrase: string,
): Promise<number> {
  return invoke<number>("decrypt_vault_path", {
    inputPath,
    outputDir,
    passphrase,
  });
}

export async function isKeyringAvailable(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("is_keyring_available");
}

export async function storeProfilePassphrase(
  profileId: string,
  passphrase: string,
): Promise<void> {
  await invoke("store_profile_passphrase", { profileId, passphrase });
}

export async function getProfilePassphrase(profileId: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("get_profile_passphrase", { profileId });
}

export async function deleteProfilePassphrase(profileId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("delete_profile_passphrase", { profileId });
}
