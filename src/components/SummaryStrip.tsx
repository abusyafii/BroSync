import { useState, type RefObject } from "react";
import {
  AlertTriangle,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Search,
  Square,
} from "lucide-react";
import { formatBytes, formatDuration } from "../lib/format";
import type { DiffStatus, DiffSummary, ScanWarning } from "../types/brosync";

interface SummaryStripProps {
  summary: DiffSummary;
  warnings: ScanWarning[];
  activeStatuses: Set<DiffStatus>;
  searchQuery: string;
  minSizeBytes: number;
  searchInputRef?: RefObject<HTMLInputElement | null>;
  onToggleStatus: (status: DiffStatus) => void;
  onSearchChange: (q: string) => void;
  onMinSizeChange: (bytes: number) => void;
  onSelectAllActionable: () => void;
  onDeselectAll: () => void;
  onExpandAll: () => void;
  onCollapseAll: () => void;
}

const PILLS: {
  status: DiffStatus;
  label: string;
  activeClass: string;
  dotClass: string;
}[] = [
  {
    status: "new",
    label: "New",
    activeClass: "border-emerald-500/45 bg-emerald-500/12 text-emerald-200",
    dotClass: "bg-emerald-400",
  },
  {
    status: "modified",
    label: "Modified",
    activeClass: "border-amber-500/45 bg-amber-500/12 text-amber-200",
    dotClass: "bg-amber-400",
  },
  {
    status: "moved",
    label: "Moved",
    activeClass: "border-cyan-500/45 bg-cyan-500/12 text-cyan-200",
    dotClass: "bg-cyan-400",
  },
  {
    status: "identical",
    label: "Identical",
    activeClass: "border-neutral-600 bg-neutral-800 text-neutral-200",
    dotClass: "bg-neutral-400",
  },
  {
    status: "destinationOnly",
    label: "Dest-Only",
    activeClass: "border-rose-500/45 bg-rose-500/12 text-rose-200",
    dotClass: "bg-rose-400",
  },
];

export function SummaryStrip({
  summary,
  warnings,
  activeStatuses,
  searchQuery,
  minSizeBytes,
  searchInputRef,
  onToggleStatus,
  onSearchChange,
  onMinSizeChange,
  onSelectAllActionable,
  onDeselectAll,
  onExpandAll,
  onCollapseAll,
}: SummaryStripProps) {
  const [showWarnings, setShowWarnings] = useState(false);

  const countFor = (s: DiffStatus) => {
    switch (s) {
      case "new":
        return { count: summary.newCount, bytes: summary.newBytes };
      case "modified":
        return { count: summary.modifiedCount, bytes: summary.modifiedBytes };
      case "moved":
        return { count: summary.movedCount, bytes: summary.movedBytes };
      case "identical":
        return { count: summary.identicalCount, bytes: summary.identicalBytes };
      case "destinationOnly":
        return { count: summary.destOnlyCount, bytes: summary.destOnlyBytes };
    }
  };

  return (
    <section className="border-b border-neutral-800/90 bg-[var(--bg-header)] px-4 py-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        {/* Status Filter Pills */}
        <div className="flex flex-wrap items-center gap-1.5">
          {PILLS.map((pill) => {
            const { count, bytes } = countFor(pill.status);
            const active = activeStatuses.has(pill.status);
            return (
              <button
                key={pill.status}
                type="button"
                onClick={() => onToggleStatus(pill.status)}
                className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors ${
                  active
                    ? pill.activeClass
                    : "border-neutral-800 bg-[var(--bg-canvas)] text-neutral-500 hover:border-neutral-700 hover:text-neutral-300"
                }`}
              >
                <span className={`h-2 w-2 rounded-full ${pill.dotClass}`} />
                <span>{pill.label}</span>
                <span className="font-semibold">{count.toLocaleString()}</span>
                <span className="text-[10px] opacity-75">({formatBytes(bytes)})</span>
              </button>
            );
          })}

          {warnings.length > 0 && (
            <button
              type="button"
              onClick={() => setShowWarnings((v) => !v)}
              className="inline-flex items-center gap-1 rounded-full border border-orange-500/40 bg-orange-500/12 px-2.5 py-1 text-xs font-medium text-orange-200 hover:bg-orange-500/20"
            >
              <AlertTriangle className="h-3.5 w-3.5 text-orange-400" />
              <span>{warnings.length} Warnings</span>
              {showWarnings ? (
                <ChevronDown className="h-3 w-3" />
              ) : (
                <ChevronRight className="h-3 w-3" />
              )}
            </button>
          )}

          <span className="ml-1 text-[11px] text-neutral-500">
            {formatDuration(summary.scanDurationMs)}
          </span>
        </div>

        {/* Search, Min Size Filter & Bulk Tree Controls */}
        <div className="flex items-center gap-1.5">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-neutral-500" />
            <input
              ref={searchInputRef}
              type="text"
              value={searchQuery}
              onChange={(e) => onSearchChange(e.target.value)}
              placeholder="Filter path (Ctrl+F)..."
              className="w-44 rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1 pl-8 pr-2.5 text-xs text-neutral-100 placeholder-neutral-500 focus:border-neutral-400 focus:outline-none"
            />
          </div>

          <select
            value={minSizeBytes}
            onChange={(e) => onMinSizeChange(Number(e.target.value) || 0)}
            title="Filter by minimum file size"
            className="cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1 pl-2 pr-6 text-[11px] text-neutral-300 focus:border-neutral-400 focus:outline-none"
          >
            <option value={0}>Any size</option>
            <option value={1024 * 1024}>&gt;= 1 MB</option>
            <option value={10 * 1024 * 1024}>&gt;= 10 MB</option>
            <option value={100 * 1024 * 1024}>&gt;= 100 MB</option>
            <option value={1024 * 1024 * 1024}>&gt;= 1 GB</option>
          </select>

          <button
            type="button"
            onClick={onSelectAllActionable}
            title="Select all actionable files"
            className="inline-flex items-center gap-1 rounded border border-neutral-800 bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-neutral-200 hover:bg-neutral-800"
          >
            <CheckSquare className="h-3 w-3 text-neutral-200" />
            All
          </button>
          <button
            type="button"
            onClick={onDeselectAll}
            title="Deselect all files"
            className="inline-flex items-center gap-1 rounded border border-neutral-800 bg-[var(--bg-surface)] px-2 py-1 text-[11px] text-neutral-300 hover:bg-neutral-800"
          >
            <Square className="h-3 w-3 text-neutral-500" />
            None
          </button>
          <button
            type="button"
            onClick={onExpandAll}
            title="Expand all folders"
            className="rounded border border-neutral-800 bg-[var(--bg-surface)] p-1 text-neutral-300 hover:bg-neutral-800"
          >
            <ChevronsUpDown className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={onCollapseAll}
            title="Collapse all folders"
            className="rounded border border-neutral-800 bg-[var(--bg-surface)] p-1 text-neutral-300 hover:bg-neutral-800"
          >
            <ChevronsDownUp className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Collapsible Scan & Compatibility Warnings Drawer */}
      {showWarnings && warnings.length > 0 && (
        <div className="mt-2 max-h-36 overflow-y-auto rounded-md border border-orange-500/30 bg-[var(--bg-input)] p-2 text-xs">
          {warnings.map((w, idx) => (
            <div
              key={`${w.relativePath}-${idx}`}
              className="flex items-start gap-2 border-b border-neutral-800/70 py-1 last:border-b-0"
            >
              <span className="shrink-0 rounded bg-orange-500/15 px-1.5 py-0.5 font-mono text-[10px] text-orange-300">
                {w.kind}
              </span>
              <span className="truncate font-mono text-neutral-300">{w.relativePath}</span>
              <span className="ml-auto shrink-0 text-neutral-400">{w.message}</span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
