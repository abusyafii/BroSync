import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  DiskSpace,
  DriveInfo,
  ScanProgressEvent,
  ScanRequest,
  ScanResult,
  SyncProgressEvent,
  SyncReport,
  SyncRequest,
} from "../types/brosync";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function pickFolder(title: string, defaultPath?: string): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const selected = await open({
    directory: true,
    multiple: false,
    title,
    defaultPath: defaultPath || undefined,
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
      "_BroSync_Archive",
    ];
  }
  return invoke<string[]>("get_default_ignore_patterns");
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

export async function cancelOperation(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("cancel_operation");
}
