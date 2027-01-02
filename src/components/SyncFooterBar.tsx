import { AlertTriangle, HardDrive, Play } from "lucide-react";
import { formatBytes } from "../lib/format";
import type { SyncMode } from "../types/brosync";

interface SyncFooterBarProps {
  selectedCopyCount: number;
  selectedMoveCount: number;
  selectedDeleteCount: number;
  selectedTransferBytes: number;
  requiredFreeBytes: number;
  destFreeBytes: number;
  destTotalBytes: number;
  destFsType: string;
  syncMode: SyncMode;
  disabled: boolean;
  onStartBackup: () => void;
}

export function SyncFooterBar({
  selectedCopyCount,
  selectedMoveCount,
  selectedDeleteCount,
  selectedTransferBytes,
  requiredFreeBytes,
  destFreeBytes,
  destTotalBytes,
  destFsType,
  syncMode,
  disabled,
  onStartBackup,
}: SyncFooterBarProps) {
  const totalSelected = selectedCopyCount + selectedMoveCount + selectedDeleteCount;
  const hasCapacityInfo = destTotalBytes > 0;
  const insufficientSpace = hasCapacityInfo && requiredFreeBytes > destFreeBytes;

  const afterFreeBytes = Math.max(0, destFreeBytes - requiredFreeBytes);
  const projectedUsedPct = hasCapacityInfo
    ? Math.min(100, Math.round(((destTotalBytes - afterFreeBytes) / destTotalBytes) * 100))
    : 0;

  return (
    <footer className="flex flex-wrap items-center justify-between gap-4 border-t border-neutral-800/80 bg-[var(--bg-header)] px-4 py-2.5">
      {/* Selection & Free-Space Summary */}
      <div className="flex flex-wrap items-center gap-4 text-xs">
        <div>
          <span className="text-neutral-400">Selected: </span>
          <strong className="text-neutral-100">{selectedCopyCount.toLocaleString()}</strong>
          <span className="text-neutral-400"> to copy</span>
          {selectedMoveCount > 0 && (
            <>
              <span className="text-neutral-600"> · </span>
              <strong className="text-cyan-400">{selectedMoveCount.toLocaleString()}</strong>
              <span className="text-cyan-300"> to rename</span>
            </>
          )}
          {selectedDeleteCount > 0 && (
            <>
              <span className="text-neutral-600"> · </span>
              <strong className="text-rose-400">{selectedDeleteCount.toLocaleString()}</strong>
              <span className="text-rose-300"> to delete</span>
            </>
          )}
          <span className="text-neutral-600"> · </span>
          <strong className="text-neutral-100">{formatBytes(selectedTransferBytes)}</strong>
        </div>

        {hasCapacityInfo && (
          <div className="flex items-center gap-2 border-l border-neutral-800 pl-4">
            <HardDrive className="h-3.5 w-3.5 text-neutral-400" />
            <div className="flex flex-col">
              <div className="flex items-center gap-2">
                <span className="text-neutral-400">
                  Dest ({destFsType}):{" "}
                  <strong className={insufficientSpace ? "text-rose-400" : "text-neutral-200"}>
                    {formatBytes(destFreeBytes)} free
                  </strong>
                </span>
                {insufficientSpace && (
                  <span className="inline-flex items-center gap-1 rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-semibold text-rose-300">
                    <AlertTriangle className="h-3 w-3" /> Need {formatBytes(requiredFreeBytes)}
                  </span>
                )}
              </div>
              <div className="mt-1 h-1.5 w-44 overflow-hidden rounded-full bg-neutral-800">
                <div
                  className={`h-full transition-all ${
                    insufficientSpace || projectedUsedPct > 95
                      ? "bg-rose-500"
                      : projectedUsedPct > 85
                        ? "bg-amber-500"
                        : "bg-neutral-300"
                  }`}
                  style={{ width: `${projectedUsedPct}%` }}
                />
              </div>
            </div>
          </div>
        )}
      </div>

      {/* Primary Action CTA */}
      <button
        type="button"
        disabled={disabled || totalSelected === 0 || insufficientSpace}
        onClick={onStartBackup}
        className={`inline-flex items-center gap-2 rounded-md px-5 py-1.5 text-xs font-semibold shadow-sm transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
          syncMode === "mirror" && selectedDeleteCount > 0
            ? "border border-rose-700/55 bg-rose-950/90 text-rose-200 hover:bg-rose-900/90"
            : "bg-neutral-200 text-neutral-950 hover:bg-neutral-50"
        }`}
      >
        <Play className="h-3.5 w-3.5 fill-current" />
        {syncMode === "mirror" && selectedDeleteCount > 0
          ? "Review & Start Mirror"
          : "Start Backup"}
      </button>
    </footer>
  );
}
