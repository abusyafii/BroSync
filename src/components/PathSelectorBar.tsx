import { useState } from "react";
import {
  ArrowLeftRight,
  FolderOpen,
  HardDrive,
  Loader2,
  LogOut,
  RefreshCw,
  Server,
  Smartphone,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import type { DriveInfo } from "../types/brosync";

interface PathSelectorBarProps {
  sourcePath: string;
  destPath: string;
  drives: DriveInfo[];
  loadingDrives: boolean;
  disabled: boolean;
  onSourceChange: (path: string) => void;
  onDestChange: (path: string) => void;
  onBrowseSource: () => void;
  onBrowseDest: () => void;
  onSwapPaths: () => void;
  onRefreshDrives: () => void;
  onEjectDrive: (mountPoint: string, name: string) => Promise<void>;
}

export function PathSelectorBar({
  sourcePath,
  destPath,
  drives,
  loadingDrives,
  disabled,
  onSourceChange,
  onDestChange,
  onBrowseSource,
  onBrowseDest,
  onSwapPaths,
  onRefreshDrives,
  onEjectDrive,
}: PathSelectorBarProps) {
  const [ejectingMount, setEjectingMount] = useState<string | null>(null);

  const handleEjectClick = async (mountPoint: string, name: string) => {
    if (ejectingMount) return;
    setEjectingMount(mountPoint);
    try {
      await onEjectDrive(mountPoint, name);
    } finally {
      setEjectingMount(null);
    }
  };

  return (
    <section className="border-t border-neutral-800 bg-[var(--bg-header)] px-4 py-3">
      {/* Bottom 2-Column Splitview: Source <-> Destination */}
      <div className="grid grid-cols-[1fr_auto_1fr] items-end gap-2.5">
        <div className="min-w-0">
          <label className="mb-1.5 flex h-4 items-center justify-between text-[11px] font-medium uppercase tracking-wider text-neutral-400">
            <span>Source (From)</span>
            {sourcePath.includes("/gvfs/mtp:") && (
              <span className="inline-flex items-center gap-1 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-semibold normal-case text-neutral-200">
                <Smartphone className="h-3 w-3 text-sky-400" /> Android MTP
              </span>
            )}
          </label>
          <div className="flex items-center gap-1.5">
            <input
              type="text"
              value={sourcePath}
              disabled={disabled}
              onChange={(e) => onSourceChange(e.target.value)}
              placeholder="Select or drop source folder here..."
              className="h-8 w-full min-w-0 rounded-md border border-neutral-800 bg-[var(--bg-input)] px-3 text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none disabled:opacity-60"
            />
            <button
              type="button"
              disabled={disabled}
              onClick={onBrowseSource}
              className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-neutral-800 bg-[var(--bg-surface)] px-3 text-xs font-medium text-neutral-200 hover:bg-neutral-800 disabled:opacity-50"
            >
              <FolderOpen className="h-3.5 w-3.5 text-neutral-300" />
              Browse
            </button>
          </div>
        </div>

        <button
          type="button"
          disabled={disabled || (!sourcePath && !destPath)}
          onClick={onSwapPaths}
          title="Swap Source and Destination"
          className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-40"
        >
          <ArrowLeftRight className="h-3.5 w-3.5" />
        </button>

        <div className="min-w-0">
          <label className="mb-1.5 flex h-4 items-center justify-between text-[11px] font-medium uppercase tracking-wider text-neutral-400">
            <span>Destination (Backup To)</span>
            {destPath.includes("/gvfs/mtp:") && (
              <span className="inline-flex items-center gap-1 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-semibold normal-case text-neutral-200">
                <Smartphone className="h-3 w-3 text-sky-400" /> Android MTP
              </span>
            )}
          </label>
          <div className="flex items-center gap-1.5">
            <input
              type="text"
              value={destPath}
              disabled={disabled}
              onChange={(e) => onDestChange(e.target.value)}
              placeholder="Select or drop destination folder here..."
              className="h-8 w-full min-w-0 rounded-md border border-neutral-800 bg-[var(--bg-input)] px-3 text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none disabled:opacity-60"
            />
            <button
              type="button"
              disabled={disabled}
              onClick={onBrowseDest}
              className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-neutral-800 bg-[var(--bg-surface)] px-3 text-xs font-medium text-neutral-200 hover:bg-neutral-800 disabled:opacity-50"
            >
              <FolderOpen className="h-3.5 w-3.5 text-neutral-300" />
              Browse
            </button>
          </div>
        </div>
      </div>

      {/* Detected External Drives, Android MTP & Network Shares */}
      <div className="mt-2.5 flex flex-wrap items-center gap-2">
        <div className="flex items-center gap-1 text-[11px] font-medium text-neutral-500">
          <span>Devices:</span>
          <button
            type="button"
            disabled={disabled || loadingDrives}
            onClick={onRefreshDrives}
            title="Refresh detected USB drives, Android MTP phones, and network shares"
            className="rounded p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-200 disabled:opacity-50"
          >
            <RefreshCw className={`h-3 w-3 ${loadingDrives ? "animate-spin" : ""}`} />
          </button>
        </div>

        {drives.length === 0 ? (
          <span className="text-[11px] text-neutral-500">
            No external drives, Android MTP phones, or network shares detected.
          </span>
        ) : (
          drives.map((drive) => {
            const usedPct =
              drive.totalBytes > 0
                ? Math.min(
                    100,
                    Math.round(((drive.totalBytes - drive.freeBytes) / drive.totalBytes) * 100),
                  )
                : 0;
            const isMtp = drive.kind === "androidMtp";
            const isNetwork = drive.kind === "networkShare";
            const isSourceSelected =
              sourcePath === drive.mountPoint || sourcePath.startsWith(`${drive.mountPoint}/`);
            const isDestSelected =
              destPath === drive.mountPoint || destPath.startsWith(`${drive.mountPoint}/`);
            const isEjecting = ejectingMount === drive.mountPoint;

            return (
              <div
                key={drive.mountPoint}
                className={`flex items-center gap-2 rounded-md border px-2.5 py-1 text-xs ${
                  isSourceSelected || isDestSelected
                    ? "border-neutral-500 bg-[var(--bg-surface)]"
                    : "border-neutral-800 bg-[var(--bg-header)]"
                }`}
              >
                {isMtp ? (
                  <Smartphone className="h-3.5 w-3.5 shrink-0 text-sky-400" />
                ) : isNetwork ? (
                  <Server className="h-3.5 w-3.5 shrink-0 text-violet-400" />
                ) : (
                  <HardDrive className="h-3.5 w-3.5 shrink-0 text-neutral-300" />
                )}

                <div className="min-w-0">
                  <div className="flex items-center gap-1.5">
                    <span className="max-w-[165px] truncate font-medium text-neutral-200">
                      {drive.name}
                    </span>
                    <span
                      className={`rounded px-1 text-[10px] uppercase ${
                        isNetwork
                          ? "bg-violet-500/15 text-violet-300"
                          : "bg-neutral-900 text-neutral-400"
                      }`}
                    >
                      {isMtp ? "MTP" : isNetwork ? `NAS · ${drive.fsType}` : drive.fsType}
                    </span>
                  </div>
                  {drive.totalBytes > 0 && (
                    <div className="mt-0.5 flex items-center gap-1.5">
                      <div className="h-1 w-14 overflow-hidden rounded-full bg-neutral-800">
                        <div
                          className={`h-full ${usedPct > 90 ? "bg-rose-500" : "bg-neutral-300"}`}
                          style={{ width: `${usedPct}%` }}
                        />
                      </div>
                      <span className="text-[10px] text-neutral-400">
                        {formatBytes(drive.freeBytes)} free
                      </span>
                    </div>
                  )}
                </div>

                <div className="ml-1 flex items-center gap-1 border-l border-neutral-800 pl-2">
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onSourceChange(drive.mountPoint)}
                    title={`Use ${drive.name} as Source`}
                    className={`rounded px-1.5 py-0.5 text-[10px] font-semibold transition-colors ${
                      isSourceSelected
                        ? "bg-neutral-100 text-neutral-950"
                        : "bg-neutral-800 text-neutral-300 hover:bg-neutral-700"
                    }`}
                  >
                    Src
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onDestChange(drive.mountPoint)}
                    title={`Use ${drive.name} as Destination`}
                    className={`rounded px-1.5 py-0.5 text-[10px] font-semibold transition-colors ${
                      isDestSelected
                        ? "bg-neutral-100 text-neutral-950"
                        : "bg-neutral-800 text-neutral-300 hover:bg-neutral-700"
                    }`}
                  >
                    Dst
                  </button>
                  <button
                    type="button"
                    disabled={disabled || isEjecting}
                    onClick={() => void handleEjectClick(drive.mountPoint, drive.name)}
                    title={`Safely eject / unmount ${drive.name}`}
                    className="rounded p-1 text-neutral-500 hover:bg-neutral-800 hover:text-amber-300 disabled:opacity-40"
                  >
                    {isEjecting ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <LogOut className="h-3 w-3" />
                    )}
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}
