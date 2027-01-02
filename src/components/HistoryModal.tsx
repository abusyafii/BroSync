import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Download,
  History,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { formatBytes, formatDate, formatDuration } from "../lib/format";
import type { SyncHistoryEntry } from "../types/brosync";

interface HistoryModalProps {
  open: boolean;
  entries: SyncHistoryEntry[];
  onExport: (entry: SyncHistoryEntry, format: "json" | "csv" | "txt") => Promise<void>;
  onClearHistory: () => Promise<void>;
  onClose: () => void;
}

export function HistoryModal({
  open,
  entries,
  onExport,
  onClearHistory,
  onClose,
}: HistoryModalProps) {
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [exportStatus, setExportStatus] = useState<{
    type: "success" | "error";
    text: string;
  } | null>(null);

  if (!open) return null;

  const handleExportClick = async (entry: SyncHistoryEntry, format: "json" | "csv" | "txt") => {
    setExportStatus(null);
    try {
      await onExport(entry, format);
      setExportStatus({
        type: "success",
        text: `Exported ${format.toUpperCase()} report successfully.`,
      });
    } catch (err) {
      setExportStatus({ type: "error", text: typeof err === "string" ? err : String(err) });
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <History className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">Backup History &amp; Reports</h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {entries.length} runs
            </span>
          </div>
          <div className="flex items-center gap-2">
            {entries.length > 0 && (
              <button
                type="button"
                onClick={() => void onClearHistory()}
                className="inline-flex items-center gap-1 rounded-md border border-neutral-800 bg-[var(--bg-surface)] px-2.5 py-1 text-[11px] text-neutral-400 hover:border-rose-500/40 hover:text-rose-300"
              >
                <Trash2 className="h-3 w-3" />
                Clear
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {exportStatus && (
          <div
            className={`border-b border-neutral-800 px-5 py-1.5 text-xs ${
              exportStatus.type === "error"
                ? "bg-rose-500/10 text-rose-300"
                : "bg-[var(--bg-header)] text-emerald-300"
            }`}
          >
            {exportStatus.text}
          </div>
        )}

        {/* Body */}
        <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto px-5 py-4 text-xs">
          {entries.length === 0 ? (
            <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
              No backup runs recorded yet. Completed sync sessions appear here with exportable logs.
            </div>
          ) : (
            entries.map((entry) => {
              const r = entry.report;
              const expanded = expandedId === entry.id;
              const hasErr = Boolean(r.abortedReason) || r.failedItems.length > 0;

              return (
                <div
                  key={entry.id}
                  className="rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3"
                >
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        {r.abortedReason ? (
                          <AlertTriangle className="h-4 w-4 shrink-0 text-rose-400" />
                        ) : r.cancelled ? (
                          <XCircle className="h-4 w-4 shrink-0 text-amber-400" />
                        ) : hasErr ? (
                          <AlertTriangle className="h-4 w-4 shrink-0 text-amber-400" />
                        ) : (
                          <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                        )}

                        <span className="font-semibold text-neutral-100">
                          {entry.profileName ?? "Manual Backup"}
                        </span>
                        <span className="font-mono text-[11px] text-neutral-400">
                          {formatDate(entry.timestamp)}
                        </span>
                        <span
                          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                            entry.mode === "mirror"
                              ? "bg-rose-500/15 text-rose-300"
                              : "bg-emerald-500/15 text-emerald-300"
                          }`}
                        >
                          {entry.mode === "mirror" ? "Mirror" : "Safe Copy"}
                        </span>
                        {entry.verifyAfterCopy && (
                          <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-emerald-300">
                            Verified ({r.verifiedCount})
                          </span>
                        )}
                        {r.resumedCount > 0 && (
                          <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] text-sky-300">
                            Resumed ({r.resumedCount})
                          </span>
                        )}
                      </div>

                      <div className="mt-1.5 space-y-0.5 font-mono text-[11px] text-neutral-400">
                        <div className="truncate">
                          <span className="text-neutral-500">From:</span> {entry.source}
                        </div>
                        <div className="truncate">
                          <span className="text-neutral-500">To:</span> {entry.destination}
                        </div>
                      </div>

                      <div className="mt-2 flex flex-wrap items-center gap-3 text-[11px] text-neutral-300">
                        <span className="text-emerald-400">+{r.copiedCount} copied</span>
                        <span className="text-amber-400">~{r.updatedCount} updated</span>
                        {r.movedCount > 0 && (
                          <span className="text-cyan-400">→{r.movedCount} moved</span>
                        )}
                        {r.archivedCount > 0 && (
                          <span className="text-cyan-300">{r.archivedCount} archived</span>
                        )}
                        {r.encryptedCount > 0 && (
                          <span className="text-violet-400">{r.encryptedCount} encrypted</span>
                        )}
                        {r.deletedCount > 0 && (
                          <span className="text-rose-400">-{r.deletedCount} deleted</span>
                        )}
                        {r.failedItems.length > 0 && (
                          <span className="text-rose-300">{r.failedItems.length} failed</span>
                        )}
                        <span className="text-neutral-500">·</span>
                        <span>{formatBytes(r.bytesTransferred)}</span>
                        <span className="text-neutral-500">·</span>
                        <span>{formatDuration(r.durationMs)}</span>
                      </div>
                    </div>

                    {/* Export & Expand Buttons */}
                    <div className="flex shrink-0 flex-col items-end gap-1.5">
                      <div className="flex items-center gap-1">
                        <Download className="mr-0.5 h-3 w-3 text-neutral-500" />
                        {(["json", "csv", "txt"] as const).map((fmt) => (
                          <button
                            key={fmt}
                            type="button"
                            onClick={() => void handleExportClick(entry, fmt)}
                            className="rounded border border-neutral-800 bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] uppercase text-neutral-300 hover:border-neutral-600 hover:text-neutral-50"
                          >
                            {fmt}
                          </button>
                        ))}
                      </div>

                      {r.actionLogs.length > 0 && (
                        <button
                          type="button"
                          onClick={() => setExpandedId(expanded ? null : entry.id)}
                          className="inline-flex items-center gap-1 text-[11px] text-neutral-400 hover:text-neutral-200"
                        >
                          {expanded ? (
                            <ChevronDown className="h-3.5 w-3.5" />
                          ) : (
                            <ChevronRight className="h-3.5 w-3.5" />
                          )}
                          <span>{r.actionLogs.length} file events</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {/* Per-file action log */}
                  {expanded && r.actionLogs.length > 0 && (
                    <div className="mt-2.5 max-h-48 overflow-y-auto rounded-md border border-neutral-800 bg-[var(--bg-input)] p-2 font-mono text-[11px]">
                      {r.actionLogs.map((log, idx) => (
                        <div
                          key={`${log.relativePath}-${idx}`}
                          className="flex items-center gap-2 border-b border-neutral-900 py-1 last:border-b-0"
                        >
                          <span
                            className={`w-16 shrink-0 uppercase ${
                              log.outcome === "failed"
                                ? "text-rose-400"
                                : log.outcome === "resumed"
                                  ? "text-sky-400"
                                  : log.outcome === "moved"
                                    ? "text-cyan-400"
                                    : log.outcome === "deleted"
                                      ? "text-rose-300"
                                      : log.outcome === "updated"
                                        ? "text-amber-300"
                                        : log.outcome === "skipped"
                                          ? "text-neutral-400"
                                          : "text-emerald-400"
                            }`}
                          >
                            {log.outcome}
                          </span>
                          <span className="min-w-0 flex-1 truncate text-neutral-200">
                            {log.relativePath}
                          </span>
                          {log.verified && (
                            <span className="shrink-0 text-[10px] text-emerald-400">[BLAKE3]</span>
                          )}
                          <span className="shrink-0 text-neutral-500">
                            {formatBytes(log.bytes)}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
