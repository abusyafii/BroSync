import { AlertTriangle, ArchiveRestore, Trash2, X } from "lucide-react";
import { formatBytes } from "../lib/format";

interface MirrorConfirmModalProps {
  open: boolean;
  deleteCount: number;
  deleteBytes: number;
  copyCount: number;
  useTrash: boolean;
  archiveBeforeOverwrite: boolean;
  onUseTrashChange: (useTrash: boolean) => void;
  onConfirm: () => void;
  onCancel: () => void;
}

export function MirrorConfirmModal({
  open,
  deleteCount,
  deleteBytes,
  copyCount,
  useTrash,
  archiveBeforeOverwrite,
  onUseTrashChange,
  onConfirm,
  onCancel,
}: MirrorConfirmModalProps) {
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="w-full max-w-md rounded-xl border border-rose-500/40 bg-[var(--bg-header)] p-5 shadow-2xl">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-rose-500/15 text-rose-400">
              <AlertTriangle className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-neutral-50">Confirm Mirror Deletions</h2>
              <p className="text-xs text-neutral-400">
                Mirror mode removes Destination-Only files not present in Source.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onCancel}
            className="rounded p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-3 text-xs">
          <div className="flex justify-between py-1">
            <span className="text-neutral-400">Files to copy / overwrite:</span>
            <strong className="text-emerald-300">{copyCount.toLocaleString()}</strong>
          </div>
          <div className="flex justify-between border-t border-neutral-800/80 py-1">
            <span className="text-neutral-400">Destination-Only files to remove:</span>
            <strong className="text-rose-400">
              {deleteCount.toLocaleString()} ({formatBytes(deleteBytes)})
            </strong>
          </div>
        </div>

        {/* Archive Info OR Safe Trash Toggle */}
        {archiveBeforeOverwrite ? (
          <div className="mt-4 flex items-start gap-2.5 rounded-lg border border-cyan-500/30 bg-cyan-500/10 p-3 text-xs">
            <ArchiveRestore className="mt-0.5 h-4 w-4 shrink-0 text-cyan-400" />
            <div>
              <div className="font-medium text-cyan-200">
                Safe Archive Active (BroSync Archive)
              </div>
              <p className="mt-0.5 text-[11px] text-neutral-300">
                Removed files will be moved into{" "}
                <code className="text-cyan-200">BroSync Archive/&lt;timestamp&gt;/</code> on the
                destination drive so you can restore them anytime.
              </p>
            </div>
          </div>
        ) : (
          <label className="mt-4 flex cursor-pointer items-start gap-2.5 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3 text-xs">
            <input
              type="checkbox"
              checked={useTrash}
              onChange={(e) => onUseTrashChange(e.target.checked)}
              className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
            />
            <div>
              <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                <Trash2 className="h-3.5 w-3.5 text-neutral-300" />
                Move removed files to Linux Trash (Recommended)
              </div>
              <p className="mt-0.5 text-[11px] text-neutral-400">
                {useTrash
                  ? "Removed files can be recovered from Trash. If Trash fails on a drive, BroSync will NOT permanently delete them."
                  : "WARNING: Unchecked — files will be permanently deleted and cannot be recovered!"}
              </p>
            </div>
          </label>
        )}

        <div className="mt-5 flex justify-end gap-2">
          <button
            type="button"
            onClick={onCancel}
            className="rounded-md border border-neutral-800 bg-neutral-900 px-3.5 py-1.5 text-xs font-medium text-neutral-200 hover:bg-neutral-800"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className="rounded-md border border-rose-700/55 bg-rose-950/90 px-4 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-900/90"
          >
            {archiveBeforeOverwrite
              ? "Archive & Sync"
              : useTrash
                ? "Move to Trash & Sync"
                : "Permanently Delete & Sync"}
          </button>
        </div>
      </div>
    </div>
  );
}
