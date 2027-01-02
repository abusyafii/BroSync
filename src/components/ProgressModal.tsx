import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  HardDrive,
  Loader2,
  LogOut,
  Pause,
  Play,
  RefreshCw,
  RotateCcw,
  X,
  XCircle,
} from "lucide-react";
import { formatBytes, formatDuration, formatEta, formatSpeed } from "../lib/format";
import type { DriveInfo, SyncProgressEvent, SyncReport } from "../types/brosync";

interface ProgressModalProps {
  open: boolean;
  isSyncing: boolean;
  isPaused: boolean;
  batchStatus?: { current: number; total: number; profileName: string } | null;
  progress: SyncProgressEvent | null;
  report: SyncReport | null;
  ejectableDrive?: DriveInfo | null;
  onPauseSync: () => void;
  onResumeSync: () => void;
  onCancelSync: () => void;
  onRetryFailed: () => void;
  onRescan: () => void;
  onEjectDrive?: (mountPoint: string, name: string) => Promise<void>;
  onClose: () => void;
}

export function ProgressModal({
  open,
  isSyncing,
  isPaused,
  batchStatus,
  progress,
  report,
  ejectableDrive,
  onPauseSync,
  onResumeSync,
  onCancelSync,
  onRetryFailed,
  onRescan,
  onEjectDrive,
  onClose,
}: ProgressModalProps) {
  const [ejecting, setEjecting] = useState(false);
  const [ejectedMessage, setEjectedMessage] = useState<string | null>(null);

  if (!open) return null;

  const pct =
    progress && progress.totalBytes > 0
      ? Math.min(100, Math.round((progress.bytesTransferred / progress.totalBytes) * 100))
      : progress && progress.totalFiles > 0
        ? Math.min(100, Math.round((progress.completedFiles / progress.totalFiles) * 100))
        : 0;

  const remainingBytes = progress
    ? Math.max(0, progress.totalBytes - progress.bytesTransferred)
    : 0;

  const pausedNow = isPaused || progress?.stage === "paused";

  const stageLabel = pausedNow
    ? "Backup paused — click Resume to continue"
    : progress?.stage === "moving"
      ? "Renaming moved files on drive..."
      : progress?.stage === "archiving"
        ? "Archiving previous version to BroSync Archive..."
        : progress?.stage === "deleting"
          ? "Removing Destination-Only files"
          : progress?.stage === "verifying"
            ? "Verifying BLAKE3 checksum on destination..."
            : progress?.stage === "flushing"
              ? "Flushing OS buffers to drive..."
              : "Copying files atomically";

  const handleSafeEject = async () => {
    if (!ejectableDrive || !onEjectDrive || ejecting) return;
    setEjecting(true);
    try {
      await onEjectDrive(ejectableDrive.mountPoint, ejectableDrive.name);
      setEjectedMessage(`'${ejectableDrive.name}' safely ejected.`);
    } catch (err) {
      setEjectedMessage(`Eject failed: ${typeof err === "string" ? err : String(err)}`);
    } finally {
      setEjecting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4">
      <div className="w-full max-w-lg rounded-xl border border-neutral-800 bg-[var(--bg-header)] p-5 shadow-2xl">
        {batchStatus && (
          <div className="mb-3 flex items-center justify-between rounded-md border border-sky-500/30 bg-sky-500/10 px-3 py-1.5 text-[11px] text-sky-200">
            <span>
              Batch Queue ({batchStatus.current}/{batchStatus.total}):{" "}
              <strong>{batchStatus.profileName}</strong>
            </span>
          </div>
        )}

        {isSyncing ? (
          <>
            <div className="flex items-center gap-2.5">
              {pausedNow ? (
                <Pause className="h-5 w-5 text-amber-400" />
              ) : progress?.stage === "flushing" ? (
                <HardDrive className="h-5 w-5 animate-pulse text-amber-400" />
              ) : (
                <Loader2 className="h-5 w-5 animate-spin text-neutral-200" />
              )}
              <div>
                <h2 className="text-sm font-semibold text-neutral-50">
                  {pausedNow ? "Backup Paused" : "Backup in Progress"}
                </h2>
                <p className="text-xs text-neutral-400">{stageLabel}</p>
              </div>
              <span className="ml-auto font-mono text-sm font-bold text-neutral-100">
                {progress?.stage === "flushing" ? "Flushing..." : `${pct}%`}
              </span>
            </div>

            <div className="mt-4 h-2 w-full overflow-hidden rounded-full bg-neutral-800">
              <div
                className={`h-full transition-all ${
                  pausedNow
                    ? "bg-amber-400"
                    : progress?.stage === "flushing"
                      ? "bg-amber-400"
                      : "bg-neutral-200"
                }`}
                style={{ width: `${progress?.stage === "flushing" ? 100 : pct}%` }}
              />
            </div>

            <div className="mt-3 grid grid-cols-3 gap-2 rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-2.5 text-xs">
              <div>
                <span className="block text-[10px] uppercase text-neutral-500">Files</span>
                <strong className="font-mono text-neutral-200">
                  {progress?.completedFiles.toLocaleString() ?? 0} /{" "}
                  {progress?.totalFiles.toLocaleString() ?? 0}
                </strong>
              </div>
              <div>
                <span className="block text-[10px] uppercase text-neutral-500">Speed</span>
                <strong className="font-mono text-neutral-100">
                  {pausedNow ? "Paused" : formatSpeed(progress?.speedBytesPerSec ?? 0)}
                </strong>
              </div>
              <div>
                <span className="block text-[10px] uppercase text-neutral-500">ETA</span>
                <strong className="font-mono text-neutral-200">
                  {pausedNow ? "—" : formatEta(remainingBytes, progress?.speedBytesPerSec ?? 0)}
                </strong>
              </div>
            </div>

            <div className="mt-2.5 truncate font-mono text-[11px] text-neutral-400">
              {progress?.currentFile || "Preparing..."}
            </div>

            <div className="mt-5 flex justify-end gap-2">
              {pausedNow ? (
                <button
                  type="button"
                  onClick={onResumeSync}
                  className="inline-flex items-center gap-1.5 rounded-md border border-emerald-500/40 bg-emerald-500/15 px-3.5 py-1.5 text-xs font-semibold text-emerald-200 hover:bg-emerald-500/25"
                >
                  <Play className="h-3.5 w-3.5 fill-current" />
                  Resume
                </button>
              ) : (
                <button
                  type="button"
                  onClick={onPauseSync}
                  className="inline-flex items-center gap-1.5 rounded-md border border-amber-500/40 bg-amber-500/15 px-3.5 py-1.5 text-xs font-semibold text-amber-200 hover:bg-amber-500/25"
                >
                  <Pause className="h-3.5 w-3.5" />
                  Pause
                </button>
              )}
              <button
                type="button"
                onClick={onCancelSync}
                className="inline-flex items-center gap-1.5 rounded-md border border-rose-500/40 bg-rose-500/15 px-3.5 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-500/25"
              >
                <XCircle className="h-3.5 w-3.5" />
                Cancel Backup
              </button>
            </div>
          </>
        ) : report ? (
          <>
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                {report.abortedReason ? (
                  <AlertTriangle className="h-6 w-6 text-rose-400" />
                ) : report.cancelled ? (
                  <XCircle className="h-6 w-6 text-amber-400" />
                ) : report.failedItems.length > 0 ? (
                  <AlertTriangle className="h-6 w-6 text-amber-400" />
                ) : (
                  <CheckCircle2 className="h-6 w-6 text-emerald-400" />
                )}
                <div>
                  <h2 className="text-sm font-semibold text-neutral-50">
                    {report.abortedReason
                      ? "Backup Aborted (Circuit Breaker)"
                      : report.cancelled
                        ? "Backup Cancelled"
                        : report.failedItems.length > 0
                          ? "Backup Completed with Errors"
                          : "Backup Complete — Safe to Disconnect"}
                  </h2>
                  <p className="text-xs text-neutral-400">
                    Finished in {formatDuration(report.durationMs)} ·{" "}
                    {formatBytes(report.bytesTransferred)} transferred
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={() => {
                  setEjectedMessage(null);
                  onClose();
                }}
                className="rounded p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            {report.abortedReason && (
              <div className="mt-3 rounded-md border border-rose-500/40 bg-rose-500/10 p-2.5 text-xs text-rose-200">
                {report.abortedReason}
              </div>
            )}

            {ejectedMessage && (
              <div className="mt-3 rounded-md border border-emerald-500/35 bg-emerald-500/10 p-2 text-xs text-emerald-200">
                {ejectedMessage}
              </div>
            )}

            <div className="mt-4 grid grid-cols-4 gap-2 text-center text-xs">
              <div className="rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-2">
                <div className="text-base font-bold text-emerald-400">{report.copiedCount}</div>
                <div className="text-[10px] text-neutral-400">Copied</div>
              </div>
              <div className="rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-2">
                <div className="text-base font-bold text-amber-400">{report.updatedCount}</div>
                <div className="text-[10px] text-neutral-400">Updated</div>
              </div>
              <div className="rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-2">
                <div className="text-base font-bold text-rose-400">{report.deletedCount}</div>
                <div className="text-[10px] text-neutral-400">Deleted</div>
              </div>
              <div className="rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-2">
                <div className="text-base font-bold text-neutral-300">{report.skippedCount}</div>
                <div className="text-[10px] text-neutral-400">Skipped</div>
              </div>
            </div>

            {(report.movedCount > 0 ||
              report.archivedCount > 0 ||
              report.encryptedCount > 0 ||
              report.resumedCount > 0 ||
              report.verifiedCount > 0 ||
              report.emptyDirsCreated > 0) && (
              <div className="mt-2.5 flex flex-wrap items-center gap-2 text-[11px]">
                {report.movedCount > 0 && (
                  <span className="rounded border border-cyan-500/30 bg-cyan-500/10 px-2 py-0.5 text-cyan-300">
                    Moved/renamed: <strong>{report.movedCount}</strong>
                  </span>
                )}
                {report.encryptedCount > 0 && (
                  <span className="rounded border border-violet-500/30 bg-violet-500/10 px-2 py-0.5 text-violet-300">
                    Encrypted (ChaCha20): <strong>{report.encryptedCount}</strong>
                  </span>
                )}
                {report.archivedCount > 0 && (
                  <span className="rounded border border-neutral-700 bg-neutral-800 px-2 py-0.5 text-neutral-200">
                    Archived to BroSync Archive: <strong>{report.archivedCount}</strong>
                  </span>
                )}
                {report.resumedCount > 0 && (
                  <span className="rounded border border-sky-500/30 bg-sky-500/10 px-2 py-0.5 text-sky-300">
                    Resumed large files: <strong>{report.resumedCount}</strong>
                  </span>
                )}
                {report.verifiedCount > 0 && (
                  <span className="rounded border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-emerald-300">
                    BLAKE3 verified: <strong>{report.verifiedCount}</strong>
                  </span>
                )}
                {report.emptyDirsCreated > 0 && (
                  <span className="rounded border border-neutral-700 bg-neutral-800 px-2 py-0.5 text-neutral-200">
                    Empty dirs created: <strong>{report.emptyDirsCreated}</strong>
                  </span>
                )}
              </div>
            )}

            {report.failedItems.length > 0 && (
              <div className="mt-3">
                <div className="mb-1 text-xs font-medium text-rose-300">
                  Failed items ({report.failedItems.length}):
                </div>
                <div className="max-h-36 overflow-y-auto rounded-md border border-rose-500/30 bg-[var(--bg-canvas)] p-2 text-[11px]">
                  {report.failedItems.map((fi, idx) => (
                    <div
                      key={`${fi.action.relativePath}-${idx}`}
                      className="border-b border-neutral-800/70 py-1 last:border-b-0"
                    >
                      <div className="truncate font-mono text-neutral-200">
                        {fi.action.relativePath}
                      </div>
                      <div className="text-rose-300">{fi.error}</div>
                    </div>
                  ))}
                </div>
              </div>
            )}

            <div className="mt-5 flex flex-wrap justify-end gap-2">
              {ejectableDrive &&
                onEjectDrive &&
                !report.cancelled &&
                !report.abortedReason &&
                report.failedItems.length === 0 && (
                  <button
                    type="button"
                    disabled={ejecting}
                    onClick={() => void handleSafeEject()}
                    className="mr-auto inline-flex items-center gap-1.5 rounded-md border border-amber-500/40 bg-amber-500/15 px-3 py-1.5 text-xs font-semibold text-amber-200 hover:bg-amber-500/25 disabled:opacity-45"
                  >
                    {ejecting ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <LogOut className="h-3.5 w-3.5" />
                    )}
                    Safely Eject {ejectableDrive.name}
                  </button>
                )}

              {report.failedItems.length > 0 && (
                <button
                  type="button"
                  onClick={onRetryFailed}
                  className="inline-flex items-center gap-1.5 rounded-md border border-amber-500/40 bg-amber-500/15 px-3.5 py-1.5 text-xs font-semibold text-amber-200 hover:bg-amber-500/25"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Retry Failed ({report.failedItems.length})
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  setEjectedMessage(null);
                  onRescan();
                }}
                className="inline-flex items-center gap-1.5 rounded-md bg-neutral-100 px-4 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-neutral-50"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                Re-scan
              </button>
              <button
                type="button"
                onClick={() => {
                  setEjectedMessage(null);
                  onClose();
                }}
                className="rounded-md border border-neutral-800 bg-neutral-900 px-3.5 py-1.5 text-xs font-medium text-neutral-200 hover:bg-neutral-800"
              >
                Close
              </button>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}
