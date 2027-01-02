import { useEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Eye,
  EyeOff,
  File,
  Folder,
  FolderOpen,
  Minus,
} from "lucide-react";
import { formatBytes, formatDate } from "../lib/format";
import type { FlatTreeRow, TriState } from "../lib/tree";
import type { DiffStatus, SyncMode, TreeSortDir, TreeSortField } from "../types/brosync";

interface DiffTreeViewProps {
  rows: FlatTreeRow[];
  syncMode: SyncMode;
  sortField: TreeSortField;
  sortDir: TreeSortDir;
  onSortChange: (field: TreeSortField) => void;
  onToggleFolder: (folderId: string) => void;
  onToggleFolderSelection: (actionablePaths: string[], currentState: TriState) => void;
  onToggleFileSelection: (relativePath: string) => void;
  onPreviewFile: (relativePath: string) => void;
  onRevealPath: (side: "source" | "dest", relativePath: string) => void;
  onAddIgnorePattern: (pattern: string) => void;
}

interface ContextMenuState {
  x: number;
  y: number;
  kind: "folder" | "file";
  relativePath: string;
  fileName: string;
  hasSource: boolean;
  hasDest: boolean;
}

function StatusBadge({ status }: { status: DiffStatus }) {
  switch (status) {
    case "new":
      return (
        <span className="inline-flex rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
          New
        </span>
      );
    case "modified":
      return (
        <span className="inline-flex rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-300">
          Modified
        </span>
      );
    case "moved":
      return (
        <span className="inline-flex rounded bg-cyan-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-cyan-300">
          Moved
        </span>
      );
    case "identical":
      return (
        <span className="inline-flex rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-400">
          Identical
        </span>
      );
    case "destinationOnly":
      return (
        <span className="inline-flex rounded bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-rose-300">
          Dest-Only
        </span>
      );
  }
}

function ActionLabel({
  status,
  syncMode,
  checked,
}: {
  status: DiffStatus;
  syncMode: SyncMode;
  checked: boolean;
}) {
  if (!checked) {
    return <span className="text-neutral-600">Skip</span>;
  }
  if (status === "new") {
    return <span className="font-medium text-emerald-400">Copy</span>;
  }
  if (status === "modified") {
    return <span className="font-medium text-amber-400">Overwrite</span>;
  }
  if (status === "moved") {
    return <span className="font-medium text-cyan-400">Rename</span>;
  }
  if (status === "destinationOnly" && syncMode === "mirror") {
    return <span className="font-medium text-rose-400">Delete</span>;
  }
  return <span className="text-neutral-600">Skip</span>;
}

export function DiffTreeView({
  rows,
  syncMode,
  sortField,
  sortDir,
  onSortChange,
  onToggleFolder,
  onToggleFolderSelection,
  onToggleFileSelection,
  onPreviewFile,
  onRevealPath,
  onAddIgnorePattern,
}: DiffTreeViewProps) {
  const parentRef = useRef<HTMLDivElement | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

  useEffect(() => {
    if (!contextMenu) return;
    const close = () => setContextMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("scroll", close, true);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("scroll", close, true);
    };
  }, [contextMenu]);

  const rowVirtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 34,
    overscan: 18,
  });

  const SortIcon = ({ field }: { field: TreeSortField }) => {
    if (sortField !== field) return null;
    return sortDir === "asc" ? (
      <ArrowUp className="inline h-3 w-3 text-neutral-200" />
    ) : (
      <ArrowDown className="inline h-3 w-3 text-neutral-200" />
    );
  };

  const extOf = (name: string): string | null => {
    const idx = name.lastIndexOf(".");
    if (idx <= 0 || idx === name.length - 1) return null;
    return `*${name.slice(idx)}`;
  };

  if (rows.length === 0) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center bg-[var(--bg-canvas)] p-8 text-center text-neutral-400">
        <p className="text-sm font-medium text-neutral-300">No files match the current filters.</p>
        <p className="mt-1 text-xs text-neutral-500">
          Toggle status pills above or clear your search/size filter to view items.
        </p>
      </div>
    );
  }

  return (
    <div className="relative flex min-h-0 flex-1 flex-col bg-[var(--bg-canvas)]">
      {/* Sortable Column Header */}
      <div className="grid grid-cols-[minmax(280px,1fr)_90px_115px_115px_135px_80px] items-center gap-2 border-b border-neutral-800/90 bg-[var(--bg-header)] px-4 py-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
        <button
          type="button"
          onClick={() => onSortChange("name")}
          className="flex items-center gap-1 text-left hover:text-neutral-100"
        >
          <span>Name / Path</span>
          <SortIcon field="name" />
        </button>
        <button
          type="button"
          onClick={() => onSortChange("status")}
          className="flex items-center gap-1 text-left hover:text-neutral-100"
        >
          <span>Status</span>
          <SortIcon field="status" />
        </button>
        <button
          type="button"
          onClick={() => onSortChange("size")}
          className="flex items-center justify-end gap-1 text-right hover:text-neutral-100"
        >
          <SortIcon field="size" />
          <span>Source Size</span>
        </button>
        <span className="text-right">Dest Size</span>
        <button
          type="button"
          onClick={() => onSortChange("modified")}
          className="flex items-center justify-end gap-1 text-right hover:text-neutral-100"
        >
          <SortIcon field="modified" />
          <span>Modified</span>
        </button>
        <span className="text-right">Action</span>
      </div>

      {/* Virtualized Scroll Viewport */}
      <div ref={parentRef} className="min-h-0 flex-1 overflow-y-auto">
        <div
          style={{
            height: `${rowVirtualizer.getTotalSize()}px`,
            width: "100%",
            position: "relative",
          }}
        >
          {rowVirtualizer.getVirtualItems().map((virtualRow) => {
            const row = rows[virtualRow.index];
            return (
              <div
                key={row.kind === "folder" ? `d:${row.id}` : `f:${row.id}`}
                onContextMenu={(e) => {
                  e.preventDefault();
                  const menuW = 220;
                  const menuH = 195;
                  const clampedX = Math.min(e.clientX, window.innerWidth - menuW - 8);
                  const clampedY = Math.min(e.clientY, window.innerHeight - menuH - 8);
                  if (row.kind === "folder") {
                    setContextMenu({
                      x: clampedX,
                      y: clampedY,
                      kind: "folder",
                      relativePath: row.id,
                      fileName: row.name,
                      hasSource: true,
                      hasDest: true,
                    });
                  } else {
                    setContextMenu({
                      x: clampedX,
                      y: clampedY,
                      kind: "file",
                      relativePath: row.entry.relativePath,
                      fileName: row.entry.fileName,
                      hasSource: row.entry.srcSize !== null,
                      hasDest: row.entry.dstSize !== null,
                    });
                  }
                }}
                style={{
                  position: "absolute",
                  top: 0,
                  left: 0,
                  width: "100%",
                  height: `${virtualRow.size}px`,
                  transform: `translateY(${virtualRow.start}px)`,
                }}
                className="group grid grid-cols-[minmax(280px,1fr)_90px_115px_115px_135px_80px] items-center gap-2 border-b border-neutral-900 px-4 text-xs hover:bg-[var(--bg-surface)]"
              >
                {row.kind === "folder" ? (
                  <>
                    <div
                      className="flex min-w-0 items-center gap-1.5"
                      style={{ paddingLeft: `${row.depth * 18}px` }}
                    >
                      <button
                        type="button"
                        disabled={row.actionablePaths.length === 0}
                        onClick={() =>
                          onToggleFolderSelection(row.actionablePaths, row.checkState)
                        }
                        className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border ${
                          row.actionablePaths.length === 0
                            ? "cursor-default border-neutral-800 bg-[var(--bg-header)]"
                            : row.checkState !== "unchecked"
                              ? "border-neutral-200 bg-neutral-200 text-neutral-950"
                              : "border-neutral-600 bg-[var(--bg-header)] hover:border-neutral-400"
                        }`}
                      >
                        {row.checkState === "checked" && <Check className="h-3 w-3 stroke-[2.5]" />}
                        {row.checkState === "indeterminate" && (
                          <Minus className="h-3 w-3 stroke-[2.5]" />
                        )}
                      </button>

                      <button
                        type="button"
                        onClick={() => onToggleFolder(row.id)}
                        className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                      >
                        {row.expanded ? (
                          <ChevronDown className="h-3.5 w-3.5 shrink-0 text-neutral-400" />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5 shrink-0 text-neutral-400" />
                        )}
                        {row.expanded ? (
                          <FolderOpen className="h-3.5 w-3.5 shrink-0 text-neutral-300" />
                        ) : (
                          <Folder className="h-3.5 w-3.5 shrink-0 text-neutral-400" />
                        )}
                        <span className="truncate font-medium text-neutral-200">{row.name}</span>
                        <span className="shrink-0 text-[10px] text-neutral-500">
                          ({row.fileCount})
                        </span>
                      </button>
                    </div>

                    <div className="flex items-center gap-1 text-[10px]">
                      {row.counts.new > 0 && (
                        <span className="text-emerald-400">+{row.counts.new}</span>
                      )}
                      {row.counts.modified > 0 && (
                        <span className="text-amber-400">~{row.counts.modified}</span>
                      )}
                      {row.counts.moved > 0 && (
                        <span className="text-cyan-400">→{row.counts.moved}</span>
                      )}
                      {row.counts.destinationOnly > 0 && (
                        <span className="text-rose-400">-{row.counts.destinationOnly}</span>
                      )}
                    </div>

                    <span className="text-right font-mono text-[11px] text-neutral-500">
                      {formatBytes(row.totalBytes)}
                    </span>
                    <span className="text-right text-neutral-700">—</span>
                    <span className="text-right text-neutral-700">—</span>
                    <span className="text-right text-neutral-700">—</span>
                  </>
                ) : (
                  <>
                    <div
                      className="flex min-w-0 items-center gap-1.5"
                      style={{ paddingLeft: `${row.depth * 18 + 20}px` }}
                    >
                      <button
                        type="button"
                        disabled={!row.selectable}
                        onClick={() => onToggleFileSelection(row.entry.relativePath)}
                        className={`flex h-4 w-4 shrink-0 items-center justify-center rounded border ${
                          !row.selectable
                            ? "cursor-default border-neutral-800 bg-[var(--bg-header)]"
                            : row.checked
                              ? "border-neutral-200 bg-neutral-200 text-neutral-950"
                              : "border-neutral-600 bg-[var(--bg-header)] hover:border-neutral-400"
                        }`}
                      >
                        {row.checked && <Check className="h-3 w-3 stroke-[2.5]" />}
                      </button>

                      <File className="h-3.5 w-3.5 shrink-0 text-neutral-500" />
                      <span
                        title={
                          row.entry.movedFrom
                            ? `Moved from: ${row.entry.movedFrom} -> ${row.entry.relativePath}`
                            : `${row.entry.relativePath} (Right-click for actions)`
                        }
                        className={`truncate ${
                          row.entry.status === "identical"
                            ? "text-neutral-500"
                            : "text-neutral-200"
                        }`}
                      >
                        {row.entry.fileName}
                      </span>

                      {row.entry.movedFrom && (
                        <span
                          title={`Renamed from ${row.entry.movedFrom}`}
                          className="max-w-[160px] shrink-0 truncate font-mono text-[10px] text-cyan-400/80"
                        >
                          ← {row.entry.movedFrom}
                        </span>
                      )}

                      {row.entry.compatibilityIssue && (
                        <span
                          title={row.entry.compatibilityIssue}
                          className="inline-flex shrink-0 items-center text-orange-400"
                        >
                          <AlertTriangle className="h-3.5 w-3.5" />
                        </span>
                      )}

                      <button
                        type="button"
                        onClick={() => onPreviewFile(row.entry.relativePath)}
                        title="Quick Diff / Preview"
                        className="ml-auto hidden shrink-0 rounded p-0.5 text-neutral-500 hover:bg-neutral-800 hover:text-sky-300 group-hover:inline-flex"
                      >
                        <Eye className="h-3.5 w-3.5" />
                      </button>
                    </div>

                    <div>
                      <StatusBadge status={row.entry.status} />
                    </div>

                    <span className="text-right font-mono text-[11px] text-neutral-300">
                      {formatBytes(row.entry.srcSize)}
                    </span>
                    <span className="text-right font-mono text-[11px] text-neutral-400">
                      {formatBytes(row.entry.dstSize)}
                    </span>
                    <span className="text-right font-mono text-[11px] text-neutral-400">
                      {formatDate(row.entry.srcMtime ?? row.entry.dstMtime)}
                    </span>
                    <div className="text-right text-[11px]">
                      <ActionLabel
                        status={row.entry.status}
                        syncMode={syncMode}
                        checked={row.checked}
                      />
                    </div>
                  </>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Right-Click Context Menu */}
      {contextMenu && (
        <div
          style={{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }}
          className="fixed z-50 w-56 rounded-lg border border-neutral-700 bg-[var(--bg-surface)] py-1 text-xs shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          {contextMenu.kind === "file" && (
            <button
              type="button"
              onClick={() => {
                onPreviewFile(contextMenu.relativePath);
                setContextMenu(null);
              }}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-neutral-200 hover:bg-neutral-800"
            >
              <Eye className="h-3.5 w-3.5 text-sky-400" />
              Quick Diff / Preview
            </button>
          )}
          {contextMenu.hasSource && (
            <button
              type="button"
              onClick={() => {
                onRevealPath("source", contextMenu.relativePath);
                setContextMenu(null);
              }}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-neutral-200 hover:bg-neutral-800"
            >
              <FolderOpen className="h-3.5 w-3.5 text-neutral-400" />
              Open Source in File Manager
            </button>
          )}
          {contextMenu.hasDest && (
            <button
              type="button"
              onClick={() => {
                onRevealPath("dest", contextMenu.relativePath);
                setContextMenu(null);
              }}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-neutral-200 hover:bg-neutral-800"
            >
              <FolderOpen className="h-3.5 w-3.5 text-neutral-400" />
              Open Dest in File Manager
            </button>
          )}
          <div className="my-1 border-t border-neutral-800" />
          <button
            type="button"
            onClick={() => {
              const pat =
                contextMenu.kind === "folder"
                  ? `${contextMenu.relativePath}/`
                  : contextMenu.relativePath;
              onAddIgnorePattern(pat);
              setContextMenu(null);
            }}
            className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-amber-200 hover:bg-neutral-800"
          >
            <EyeOff className="h-3.5 w-3.5 text-amber-400" />
            Add &ldquo;{contextMenu.fileName}&rdquo; to Ignore Rules
          </button>
          {contextMenu.kind === "file" && extOf(contextMenu.fileName) && (
            <button
              type="button"
              onClick={() => {
                const extPat = extOf(contextMenu.fileName);
                if (extPat) onAddIgnorePattern(extPat);
                setContextMenu(null);
              }}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-amber-200 hover:bg-neutral-800"
            >
              <EyeOff className="h-3.5 w-3.5 text-amber-400" />
              Ignore All {extOf(contextMenu.fileName)} Files
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard?.writeText(contextMenu.relativePath);
              setContextMenu(null);
            }}
            className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-neutral-300 hover:bg-neutral-800"
          >
            <Copy className="h-3.5 w-3.5 text-neutral-400" />
            Copy Relative Path
          </button>
        </div>
      )}
    </div>
  );
}
