import { useEffect, useState } from "react";
import {
  AlertTriangle,
  Cpu,
  Filter,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Trash2,
  X,
  Zap,
} from "lucide-react";
import { BroSyncLogo } from "./BroSyncLogo";
import type { CompareMethod, SyncMode } from "../types/brosync";

interface SettingsModalProps {
  open: boolean;
  syncMode: SyncMode;
  compareMethod: CompareMethod;
  useTrash: boolean;
  defaultIgnorePatterns: string[];
  customIgnorePatterns: string[];
  disabled: boolean;
  onSyncModeChange: (mode: SyncMode) => void;
  onCompareMethodChange: (method: CompareMethod) => void;
  onUseTrashChange: (useTrash: boolean) => void;
  onCustomIgnoreChange: (patterns: string[]) => void;
  onClose: () => void;
}

const COMPARE_OPTIONS: {
  id: CompareMethod;
  title: string;
  desc: string;
  icon: typeof Zap;
}[] = [
  {
    id: "fastMetadata",
    title: "Fast (Metadata)",
    desc: "Size + modified time with 2s tolerance for FAT32/exFAT drives.",
    icon: Zap,
  },
  {
    id: "sizeOnly",
    title: "Size Only (MTP)",
    desc: "Compares byte size only — ideal for Android MTP with shifted timestamps.",
    icon: Smartphone,
  },
  {
    id: "contentHash",
    title: "Deep (BLAKE3)",
    desc: "Byte-level BLAKE3 hash computed lazily only when file sizes match.",
    icon: Cpu,
  },
];

export function SettingsModal({
  open,
  syncMode,
  compareMethod,
  useTrash,
  defaultIgnorePatterns,
  customIgnorePatterns,
  disabled,
  onSyncModeChange,
  onCompareMethodChange,
  onUseTrashChange,
  onCustomIgnoreChange,
  onClose,
}: SettingsModalProps) {
  const [draftIgnore, setDraftIgnore] = useState(customIgnorePatterns.join("\n"));

  useEffect(() => {
    if (open) {
      setDraftIgnore(customIgnorePatterns.join("\n"));
    }
  }, [open, customIgnorePatterns]);

  if (!open) return null;

  const handleSaveAndClose = () => {
    const parsed = draftIgnore
      .split("\n")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    onCustomIgnoreChange(parsed);
    onClose();
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[#141414] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <SlidersHorizontal className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">Settings</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Scrollable Body */}
        <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4 text-xs">
          {/* Section 1: Comparison Method */}
          <div>
            <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              Comparison Method
            </h3>
            <div className="grid grid-cols-3 gap-2">
              {COMPARE_OPTIONS.map((opt) => {
                const Icon = opt.icon;
                const active = compareMethod === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    disabled={disabled}
                    onClick={() => onCompareMethodChange(opt.id)}
                    className={`flex flex-col items-start gap-1.5 rounded-lg border p-3 text-left transition-colors ${
                      active
                        ? "border-neutral-200 bg-neutral-100/10 text-white"
                        : "border-neutral-800 bg-[#101010] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-900"
                    }`}
                  >
                    <Icon
                      className={`h-4 w-4 ${active ? "text-white" : "text-neutral-400"}`}
                    />
                    <span className="font-semibold">{opt.title}</span>
                    <span className="text-[11px] leading-snug text-neutral-400">
                      {opt.desc}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Section 2: Sync Mode & Mirror Safety */}
          <div>
            <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              Sync Mode &amp; Safety
            </h3>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[#101010] p-3">
              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="font-medium text-neutral-100">Default Sync Mode</div>
                  <div className="text-[11px] text-neutral-400">
                    Safe Copy never deletes files on Destination. Mirror removes orphans.
                  </div>
                </div>
                <div className="inline-flex shrink-0 rounded-md border border-neutral-800 bg-[#0A0A0A] p-0.5">
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onSyncModeChange("safeCopy")}
                    className={`inline-flex items-center gap-1 rounded px-2.5 py-1 font-medium transition-colors ${
                      syncMode === "safeCopy"
                        ? "bg-emerald-600 text-white shadow-sm"
                        : "text-neutral-400 hover:text-emerald-300"
                    }`}
                  >
                    <ShieldCheck className="h-3.5 w-3.5" />
                    Safe Copy
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onSyncModeChange("mirror")}
                    className={`inline-flex items-center gap-1 rounded px-2.5 py-1 font-medium transition-colors ${
                      syncMode === "mirror"
                        ? "bg-rose-600 text-white shadow-sm"
                        : "text-neutral-400 hover:text-rose-300"
                    }`}
                  >
                    <AlertTriangle className="h-3.5 w-3.5" />
                    Mirror
                  </button>
                </div>
              </div>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={useTrash}
                  disabled={disabled}
                  onChange={(e) => onUseTrashChange(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <Trash2 className="h-3.5 w-3.5 text-neutral-300" />
                    Move deleted files to Linux Trash in Mirror mode (Recommended)
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Keeps removed Destination-Only files recoverable. If Trash fails on a drive,
                    BroSync will never silently permanently delete them.
                  </div>
                </div>
              </label>
            </div>
          </div>

          {/* Section 3: Ignore Rules */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Filter className="h-3.5 w-3.5" />
              <span>Ignore Rules (Glob Patterns)</span>
            </div>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[#101010] p-3">
              <div>
                <div className="mb-1.5 text-[11px] text-neutral-400">
                  Built-in defaults (always active):
                </div>
                <div className="flex flex-wrap gap-1">
                  {defaultIgnorePatterns.map((pat) => (
                    <span
                      key={pat}
                      className="rounded border border-neutral-800 bg-[#181818] px-1.5 py-0.5 font-mono text-[10px] text-neutral-300"
                    >
                      {pat}
                    </span>
                  ))}
                </div>
              </div>

              <div>
                <label className="mb-1 block text-[11px] text-neutral-400">
                  Custom ignore patterns (one per line, e.g.{" "}
                  <code className="text-neutral-300">*.log</code>,{" "}
                  <code className="text-neutral-300">cache/*</code>):
                </label>
                <textarea
                  rows={4}
                  disabled={disabled}
                  value={draftIgnore}
                  onChange={(e) => setDraftIgnore(e.target.value)}
                  placeholder={"*.log\nbuild/\n*.iso"}
                  className="w-full rounded-md border border-neutral-800 bg-[#0A0A0A] p-2 font-mono text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none"
                />
              </div>
            </div>
          </div>

          {/* Section 4: About */}
          <div className="flex items-center justify-between rounded-lg border border-neutral-800 bg-[#101010] px-3.5 py-2.5">
            <div className="flex items-center gap-2.5">
              <BroSyncLogo className="h-7 w-7" />
              <div>
                <div className="font-semibold text-neutral-100">BroSync</div>
                <div className="text-[11px] text-neutral-400">
                  Obsidian &amp; Silver · One-Way Backup Engine
                </div>
              </div>
            </div>
            <span className="rounded border border-neutral-800 bg-[#181818] px-2 py-0.5 font-mono text-[10px] text-neutral-300">
              v0.1.0
            </span>
          </div>
        </div>

        {/* Footer */}
        <div className="flex justify-end gap-2 border-t border-neutral-800 bg-[#121212] px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-neutral-800 bg-neutral-900 px-3.5 py-1.5 text-xs font-medium text-neutral-300 hover:bg-neutral-800 hover:text-white"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={handleSaveAndClose}
            className="rounded-md bg-neutral-100 px-4 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-white"
          >
            Save Settings
          </button>
        </div>
      </div>
    </div>
  );
}
