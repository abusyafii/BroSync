import { useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  ArchiveRestore,
  CheckCircle2,
  RefreshCw,
  RotateCcw,
  Search,
  X,
} from "lucide-react";
import { formatBytes, formatDate } from "../lib/format";
import { listArchivedVersions, restoreArchivedVersion } from "../lib/tauri";
import type { ArchivedVersion } from "../types/brosync";

interface ArchiveModalProps {
  open: boolean;
  sourcePath: string;
  destPath: string;
  onClose: () => void;
}

export function ArchiveModal({ open, sourcePath, destPath, onClose }: ArchiveModalProps) {
  const [versions, setVersions] = useState<ArchivedVersion[]>([]);
  const [loading, setLoading] = useState(false);
  const [query, setQuery] = useState("");
  const [feedback, setFeedback] = useState<{ type: "success" | "error"; text: string } | null>(
    null,
  );
  const [restoringPath, setRestoringPath] = useState<string | null>(null);

  const loadVersions = async () => {
    if (!destPath.trim()) {
      setVersions([]);
      return;
    }
    setLoading(true);
    setFeedback(null);
    try {
      const list = await listArchivedVersions(destPath.trim());
      setVersions(list);
    } catch (err) {
      setFeedback({ type: "error", text: typeof err === "string" ? err : String(err) });
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (open) {
      void loadVersions();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, destPath]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return versions;
    return versions.filter(
      (v) =>
        v.relativePath.toLowerCase().includes(q) || v.snapshotId.toLowerCase().includes(q),
    );
  }, [versions, query]);

  if (!open) return null;

  const handleRestore = async (v: ArchivedVersion, target: "dest" | "source") => {
    const root = target === "dest" ? destPath.trim() : sourcePath.trim();
    if (!root) return;
    setRestoringPath(v.archiveFilePath);
    setFeedback(null);
    try {
      const restoredTo = await restoreArchivedVersion(v.archiveFilePath, root, v.relativePath);
      setFeedback({ type: "success", text: `Restored to ${restoredTo}` });
    } catch (err) {
      setFeedback({
        type: "error",
        text: `Restore failed: ${typeof err === "string" ? err : String(err)}`,
      });
    } finally {
      setRestoringPath(null);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <ArchiveRestore className="h-4 w-4 text-cyan-400" />
            <h2 className="text-sm font-semibold text-neutral-100">
              Version Archive (BroSync Archive)
            </h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {versions.length} versions
            </span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={loading || !destPath.trim()}
              onClick={() => void loadVersions()}
              className="rounded-md border border-neutral-800 bg-[var(--bg-surface)] p-1.5 text-neutral-300 hover:bg-neutral-800 disabled:opacity-40"
              title="Refresh archive"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            </button>
            <button
              type="button"
              onClick={onClose}
              className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Search & Destination Info */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-neutral-800/80 bg-[var(--bg-header)] px-5 py-2.5 text-xs">
          <div className="min-w-0 truncate font-mono text-[11px] text-neutral-400">
            Destination:{" "}
            <span className="text-neutral-200">{destPath || "Not selected"}</span>
          </div>
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-neutral-500" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter filename or snapshot..."
              className="w-56 rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1 pl-8 pr-2.5 text-xs text-neutral-100 placeholder-neutral-500 focus:border-neutral-400 focus:outline-none"
            />
          </div>
        </div>

        {feedback && (
          <div
            className={`flex items-center gap-2 border-b border-neutral-800 px-5 py-1.5 text-xs ${
              feedback.type === "error"
                ? "bg-rose-500/10 text-rose-300"
                : "bg-emerald-500/10 text-emerald-300"
            }`}
          >
            {feedback.type === "error" ? (
              <AlertCircle className="h-3.5 w-3.5 shrink-0" />
            ) : (
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
            )}
            <span className="truncate">{feedback.text}</span>
          </div>
        )}

        {/* Body */}
        <div className="min-h-0 flex-1 space-y-2 overflow-y-auto px-5 py-4 text-xs">
          {!destPath.trim() ? (
            <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
              Select a Destination folder in the bottom split panel to browse its{" "}
              <code className="text-neutral-300">BroSync Archive</code> snapshots.
            </div>
          ) : loading ? (
            <div className="p-8 text-center text-neutral-400">Scanning archive snapshots...</div>
          ) : filtered.length === 0 ? (
            <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
              No archived versions found in{" "}
              <code className="text-neutral-300">BroSync Archive</code>. Enable{" "}
              <strong className="text-neutral-300">Archive replaced/deleted files</strong> in
              Settings to keep recoverable snapshots before overwrites.
            </div>
          ) : (
            filtered.map((v) => {
              const busyItem = restoringPath === v.archiveFilePath;
              return (
                <div
                  key={v.archiveFilePath}
                  className="flex items-center justify-between gap-3 rounded-lg border border-neutral-800 bg-[var(--bg-header)] px-3 py-2.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span className="rounded bg-cyan-500/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-cyan-300">
                        {v.snapshotId}
                      </span>
                      <span className="truncate font-mono text-neutral-100">{v.relativePath}</span>
                    </div>
                    <div className="mt-1 flex items-center gap-3 text-[11px] text-neutral-500">
                      <span>{formatBytes(v.sizeBytes)}</span>
                      <span>·</span>
                      <span>Modified: {formatDate(v.mtime)}</span>
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    <button
                      type="button"
                      disabled={busyItem}
                      onClick={() => void handleRestore(v, "dest")}
                      className="inline-flex items-center gap-1 rounded-md bg-neutral-100 px-2.5 py-1 text-[11px] font-semibold text-neutral-950 hover:bg-neutral-50 disabled:opacity-40"
                    >
                      <RotateCcw className="h-3 w-3" />
                      Restore to Dest
                    </button>
                    {sourcePath.trim() && (
                      <button
                        type="button"
                        disabled={busyItem}
                        onClick={() => void handleRestore(v, "source")}
                        className="rounded-md border border-neutral-700 bg-neutral-800 px-2.5 py-1 text-[11px] font-medium text-neutral-200 hover:bg-neutral-700 disabled:opacity-40"
                      >
                        To Source
                      </button>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
