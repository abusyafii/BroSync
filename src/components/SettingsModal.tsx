import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArchiveRestore,
  Cpu,
  Filter,
  FolderPlus,
  Gauge,
  Link2,
  Lock,
  Monitor,
  Moon,
  MoveRight,
  Power,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Trash2,
  Unlock,
  X,
  Zap,
} from "lucide-react";
import { BroSyncLogo } from "./BroSyncLogo";
import {
  decryptVaultPath,
  getAutostartEnabled,
  getIgnorePresets,
  pickFolder,
  setAutostartEnabled,
} from "../lib/tauri";
import type { CompareMethod, IgnorePreset, SymlinkPolicy, SyncMode } from "../types/brosync";

interface SettingsModalProps {
  open: boolean;
  syncMode: SyncMode;
  compareMethod: CompareMethod;
  useTrash: boolean;
  verifyAfterCopy: boolean;
  detectMoves: boolean;
  archiveBeforeOverwrite: boolean;
  archiveMaxVersions: number;
  archiveMaxAgeDays: number;
  archiveMaxGb: number;
  throttleMbPerSec: number;
  parallelWorkers: number;
  closeToTray: boolean;
  preventSleep: boolean;
  respectIgnoreFiles: boolean;
  syncEmptyDirs: boolean;
  symlinkPolicy: SymlinkPolicy;
  encryptPassphrase: string;
  logsPath: string;
  defaultIgnorePatterns: string[];
  customIgnorePatterns: string[];
  disabled: boolean;
  onSyncModeChange: (mode: SyncMode) => void;
  onCompareMethodChange: (method: CompareMethod) => void;
  onUseTrashChange: (useTrash: boolean) => void;
  onVerifyAfterCopyChange: (verify: boolean) => void;
  onDetectMovesChange: (detect: boolean) => void;
  onArchiveBeforeOverwriteChange: (archive: boolean) => void;
  onArchiveRetentionChange: (maxVersions: number, maxAgeDays: number, maxGb: number) => void;
  onThrottleChange: (mbPerSec: number) => void;
  onParallelWorkersChange: (workers: number) => void;
  onCloseToTrayChange: (v: boolean) => void;
  onPreventSleepChange: (v: boolean) => void;
  onRespectIgnoreFilesChange: (v: boolean) => void;
  onSyncEmptyDirsChange: (v: boolean) => void;
  onSymlinkPolicyChange: (policy: SymlinkPolicy) => void;
  onEncryptPassphraseChange: (passphrase: string) => void;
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
  verifyAfterCopy,
  detectMoves,
  archiveBeforeOverwrite,
  archiveMaxVersions,
  archiveMaxAgeDays,
  archiveMaxGb,
  throttleMbPerSec,
  parallelWorkers,
  closeToTray,
  preventSleep,
  respectIgnoreFiles,
  syncEmptyDirs,
  symlinkPolicy,
  encryptPassphrase,
  logsPath,
  defaultIgnorePatterns,
  customIgnorePatterns,
  disabled,
  onSyncModeChange,
  onCompareMethodChange,
  onUseTrashChange,
  onVerifyAfterCopyChange,
  onDetectMovesChange,
  onArchiveBeforeOverwriteChange,
  onArchiveRetentionChange,
  onThrottleChange,
  onParallelWorkersChange,
  onCloseToTrayChange,
  onPreventSleepChange,
  onRespectIgnoreFilesChange,
  onSyncEmptyDirsChange,
  onSymlinkPolicyChange,
  onEncryptPassphraseChange,
  onCustomIgnoreChange,
  onClose,
}: SettingsModalProps) {
  const [draftSyncMode, setDraftSyncMode] = useState<SyncMode>(syncMode);
  const [draftCompare, setDraftCompare] = useState<CompareMethod>(compareMethod);
  const [draftUseTrash, setDraftUseTrash] = useState(useTrash);
  const [draftVerify, setDraftVerify] = useState(verifyAfterCopy);
  const [draftDetectMoves, setDraftDetectMoves] = useState(detectMoves);
  const [draftArchive, setDraftArchive] = useState(archiveBeforeOverwrite);
  const [draftMaxVersions, setDraftMaxVersions] = useState(archiveMaxVersions);
  const [draftMaxAgeDays, setDraftMaxAgeDays] = useState(archiveMaxAgeDays);
  const [draftMaxGb, setDraftMaxGb] = useState(archiveMaxGb);
  const [draftThrottle, setDraftThrottle] = useState(throttleMbPerSec);
  const [draftWorkers, setDraftWorkers] = useState(parallelWorkers);
  const [draftCloseToTray, setDraftCloseToTray] = useState(closeToTray);
  const [draftPreventSleep, setDraftPreventSleep] = useState(preventSleep);
  const [draftAutostart, setDraftAutostart] = useState(false);
  const [draftRespectIgnore, setDraftRespectIgnore] = useState(respectIgnoreFiles);
  const [draftEmptyDirs, setDraftEmptyDirs] = useState(syncEmptyDirs);
  const [draftSymlinks, setDraftSymlinks] = useState<SymlinkPolicy>(symlinkPolicy);
  const [draftPassphrase, setDraftPassphrase] = useState(encryptPassphrase);
  const [draftIgnore, setDraftIgnore] = useState(customIgnorePatterns.join("\n"));
  const [presets, setPresets] = useState<IgnorePreset[]>([]);
  const [decryptFeedback, setDecryptFeedback] = useState<{
    type: "success" | "error";
    text: string;
  } | null>(null);
  const [decrypting, setDecrypting] = useState(false);

  useEffect(() => {
    if (open) {
      setDraftSyncMode(syncMode);
      setDraftCompare(compareMethod);
      setDraftUseTrash(useTrash);
      setDraftVerify(verifyAfterCopy);
      setDraftDetectMoves(detectMoves);
      setDraftArchive(archiveBeforeOverwrite);
      setDraftMaxVersions(archiveMaxVersions);
      setDraftMaxAgeDays(archiveMaxAgeDays);
      setDraftMaxGb(archiveMaxGb);
      setDraftThrottle(throttleMbPerSec);
      setDraftWorkers(parallelWorkers);
      setDraftCloseToTray(closeToTray);
      setDraftPreventSleep(preventSleep);
      setDraftRespectIgnore(respectIgnoreFiles);
      setDraftEmptyDirs(syncEmptyDirs);
      setDraftSymlinks(symlinkPolicy);
      setDraftPassphrase(encryptPassphrase);
      setDraftIgnore(customIgnorePatterns.join("\n"));
      setDecryptFeedback(null);
      void getAutostartEnabled().then(setDraftAutostart);
      void getIgnorePresets().then(setPresets);
    }
  }, [
    open,
    syncMode,
    compareMethod,
    useTrash,
    verifyAfterCopy,
    detectMoves,
    archiveBeforeOverwrite,
    archiveMaxVersions,
    archiveMaxAgeDays,
    archiveMaxGb,
    throttleMbPerSec,
    parallelWorkers,
    closeToTray,
    preventSleep,
    respectIgnoreFiles,
    syncEmptyDirs,
    symlinkPolicy,
    encryptPassphrase,
    customIgnorePatterns,
  ]);

  if (!open) return null;

  const applyIgnorePreset = (preset: IgnorePreset) => {
    const existing = draftIgnore
      .split("\n")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const merged = Array.from(new Set([...existing, ...preset.patterns]));
    setDraftIgnore(merged.join("\n"));
  };

  const handleSaveAndClose = () => {
    if (draftSyncMode !== syncMode) onSyncModeChange(draftSyncMode);
    if (draftCompare !== compareMethod) onCompareMethodChange(draftCompare);
    if (draftUseTrash !== useTrash) onUseTrashChange(draftUseTrash);
    if (draftVerify !== verifyAfterCopy) onVerifyAfterCopyChange(draftVerify);
    if (draftDetectMoves !== detectMoves) onDetectMovesChange(draftDetectMoves);
    if (draftArchive !== archiveBeforeOverwrite) onArchiveBeforeOverwriteChange(draftArchive);
    if (
      draftMaxVersions !== archiveMaxVersions ||
      draftMaxAgeDays !== archiveMaxAgeDays ||
      draftMaxGb !== archiveMaxGb
    ) {
      onArchiveRetentionChange(draftMaxVersions, draftMaxAgeDays, draftMaxGb);
    }
    if (draftThrottle !== throttleMbPerSec) onThrottleChange(draftThrottle);
    if (draftWorkers !== parallelWorkers) onParallelWorkersChange(draftWorkers);
    if (draftCloseToTray !== closeToTray) onCloseToTrayChange(draftCloseToTray);
    if (draftPreventSleep !== preventSleep) onPreventSleepChange(draftPreventSleep);
    if (draftRespectIgnore !== respectIgnoreFiles) onRespectIgnoreFilesChange(draftRespectIgnore);
    if (draftEmptyDirs !== syncEmptyDirs) onSyncEmptyDirsChange(draftEmptyDirs);
    if (draftSymlinks !== symlinkPolicy) onSymlinkPolicyChange(draftSymlinks);
    if (draftPassphrase !== encryptPassphrase) onEncryptPassphraseChange(draftPassphrase);

    void setAutostartEnabled(draftAutostart);

    const parsed = draftIgnore
      .split("\n")
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    onCustomIgnoreChange(parsed);
    onClose();
  };

  const handleDecryptVaultFolder = async () => {
    if (!draftPassphrase.trim()) {
      setDecryptFeedback({
        type: "error",
        text: "Enter your vault passphrase above before decrypting.",
      });
      return;
    }
    const vaultDir = await pickFolder("Select Encrypted Vault Folder (.brosync.enc files)");
    if (!vaultDir) return;
    const outDir = await pickFolder("Select Output Folder for Decrypted Files");
    if (!outDir) return;

    setDecrypting(true);
    setDecryptFeedback(null);
    try {
      const count = await decryptVaultPath(vaultDir, outDir, draftPassphrase);
      setDecryptFeedback({
        type: "success",
        text: `Decrypted ${count} file(s) into ${outDir}`,
      });
    } catch (err) {
      setDecryptFeedback({
        type: "error",
        text: `Decryption failed: ${typeof err === "string" ? err : String(err)}`,
      });
    } finally {
      setDecrypting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <SlidersHorizontal className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">Settings</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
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
                const active = draftCompare === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    disabled={disabled}
                    onClick={() => setDraftCompare(opt.id)}
                    className={`flex flex-col items-start gap-1.5 rounded-lg border p-3 text-left transition-colors ${
                      active
                        ? "border-neutral-200 bg-neutral-100/10 text-neutral-50"
                        : "border-neutral-800 bg-[var(--bg-header)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-900"
                    }`}
                  >
                    <Icon className={`h-4 w-4 ${active ? "text-neutral-50" : "text-neutral-400"}`} />
                    <span className="font-semibold">{opt.title}</span>
                    <span className="text-[11px] leading-snug text-neutral-400">{opt.desc}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Section 2: Background, Tray & Power (v1.1) */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Monitor className="h-3.5 w-3.5" />
              <span>Background, System Tray &amp; Power</span>
            </div>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
              <label className="flex cursor-pointer items-start gap-2.5">
                <input
                  type="checkbox"
                  checked={draftCloseToTray}
                  onChange={(e) => setDraftCloseToTray(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <Monitor className="h-3.5 w-3.5 text-sky-400" />
                    Minimize to System Tray on close
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Keeps BroSync running quietly in the background for USB hotplug alerts and
                    scheduled backups.
                  </div>
                </div>
              </label>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={draftAutostart}
                  onChange={(e) => setDraftAutostart(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <Power className="h-3.5 w-3.5 text-emerald-400" />
                    Launch BroSync automatically on login
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Creates an OS startup entry (XDG autostart on Linux) so drive monitoring starts
                    with your session.
                  </div>
                </div>
              </label>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={draftPreventSleep}
                  onChange={(e) => setDraftPreventSleep(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <Moon className="h-3.5 w-3.5 text-amber-400" />
                    Prevent system sleep during active scans &amp; backups (Recommended)
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Holds an OS sleep inhibitor (<code className="text-neutral-300">systemd-inhibit</code>{" "}
                    / <code className="text-neutral-300">caffeinate</code>) until transfers complete.
                  </div>
                </div>
              </label>
            </div>
          </div>

          {/* Section 3: Sync Mode & Safety */}
          <div>
            <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              Sync Mode &amp; Safety
            </h3>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="font-medium text-neutral-100">Default Sync Mode</div>
                  <div className="text-[11px] text-neutral-400">
                    Safe Copy never deletes files on Destination. Mirror removes orphans.
                  </div>
                </div>
                <div className="inline-flex shrink-0 rounded-md border border-neutral-800 bg-[var(--bg-input)] p-0.5">
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => setDraftSyncMode("safeCopy")}
                    className={`inline-flex items-center gap-1 rounded px-2.5 py-1 font-medium transition-colors ${
                      draftSyncMode === "safeCopy"
                        ? "border border-emerald-700/45 bg-emerald-950/85 text-emerald-200/95"
                        : "border border-transparent text-neutral-400 hover:text-neutral-200"
                    }`}
                  >
                    <ShieldCheck className="h-3.5 w-3.5 text-emerald-400/85" />
                    Safe Copy
                  </button>
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => setDraftSyncMode("mirror")}
                    className={`inline-flex items-center gap-1 rounded px-2.5 py-1 font-medium transition-colors ${
                      draftSyncMode === "mirror"
                        ? "border border-rose-700/45 bg-rose-950/85 text-rose-200/95"
                        : "border border-transparent text-neutral-400 hover:text-neutral-200"
                    }`}
                  >
                    <AlertTriangle className="h-3.5 w-3.5 text-rose-400/85" />
                    Mirror
                  </button>
                </div>
              </div>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={draftUseTrash}
                  disabled={disabled}
                  onChange={(e) => setDraftUseTrash(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <Trash2 className="h-3.5 w-3.5 text-neutral-300" />
                    Move deleted files to Linux Trash in Mirror mode (Recommended)
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Keeps removed Destination-Only files recoverable. Never silently permanently
                    deletes if Trash fails.
                  </div>
                </div>
              </label>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={draftVerify}
                  disabled={disabled}
                  onChange={(e) => setDraftVerify(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
                    Verify copied files with BLAKE3 read-back
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Re-reads each copied file from the destination drive after flush to catch
                    faulty cables or dying flash storage.
                  </div>
                </div>
              </label>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={draftDetectMoves}
                  disabled={disabled}
                  onChange={(e) => setDraftDetectMoves(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <MoveRight className="h-3.5 w-3.5 text-cyan-400" />
                    Smart Move &amp; Rename Detection
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Detects reorganized folders/files via two-stage BLAKE3 fingerprinting and uses
                    instant <code className="text-neutral-300">fs::rename</code>.
                  </div>
                </div>
              </label>

              <div className="border-t border-neutral-800/80 pt-2.5">
                <label className="flex cursor-pointer items-start gap-2.5">
                  <input
                    type="checkbox"
                    checked={draftArchive}
                    disabled={disabled}
                    onChange={(e) => setDraftArchive(e.target.checked)}
                    className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                  />
                  <div>
                    <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                      <ArchiveRestore className="h-3.5 w-3.5 text-cyan-400" />
                      Archive replaced/deleted files (BroSync Archive)
                    </div>
                    <div className="text-[11px] text-neutral-400">
                      Moves previous versions into{" "}
                      <code className="text-neutral-300">BroSync Archive/&lt;timestamp&gt;/</code>{" "}
                      before overwriting or deleting.
                    </div>
                  </div>
                </label>

                {draftArchive && (
                  <div className="mt-2.5 grid grid-cols-3 gap-2 pl-6">
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Keep last versions</span>
                      <input
                        type="number"
                        min={1}
                        max={100}
                        value={draftMaxVersions}
                        onChange={(e) =>
                          setDraftMaxVersions(Math.max(1, Number(e.target.value) || 5))
                        }
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Keep for days</span>
                      <input
                        type="number"
                        min={1}
                        max={3650}
                        value={draftMaxAgeDays}
                        onChange={(e) =>
                          setDraftMaxAgeDays(Math.max(1, Number(e.target.value) || 30))
                        }
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Max archive (GB)</span>
                      <input
                        type="number"
                        min={1}
                        max={1000}
                        value={draftMaxGb}
                        onChange={(e) => setDraftMaxGb(Math.max(1, Number(e.target.value) || 10))}
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                  </div>
                )}
              </div>

              {/* Empty Dirs & Symlink Policy (v1.3) */}
              <div className="grid grid-cols-2 gap-3 border-t border-neutral-800/80 pt-2.5">
                <label className="flex cursor-pointer items-start gap-2">
                  <input
                    type="checkbox"
                    checked={draftEmptyDirs}
                    disabled={disabled}
                    onChange={(e) => setDraftEmptyDirs(e.target.checked)}
                    className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                  />
                  <div>
                    <div className="flex items-center gap-1 font-medium text-neutral-100">
                      <FolderPlus className="h-3.5 w-3.5 text-neutral-300" />
                      Sync Empty Directories
                    </div>
                    <div className="text-[10px] text-neutral-400">
                      Recreates empty source folders on destination.
                    </div>
                  </div>
                </label>

                <label className="block">
                  <span className="mb-1 flex items-center gap-1 font-medium text-neutral-200">
                    <Link2 className="h-3.5 w-3.5 text-neutral-400" />
                    Symbolic Links Policy
                  </span>
                  <select
                    disabled={disabled}
                    value={draftSymlinks}
                    onChange={(e) => setDraftSymlinks(e.target.value as SymlinkPolicy)}
                    className="w-full cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1 pl-2 pr-7 text-[11px] text-neutral-100"
                  >
                    <option value="skip">Skip Symlinks (Safe Default)</option>
                    <option value="follow">Follow &amp; Copy Target</option>
                    <option value="preserve">Preserve Symlink (POSIX)</option>
                  </select>
                </label>
              </div>
            </div>
          </div>

          {/* Section 4: Performance & I/O Controls */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Gauge className="h-3.5 w-3.5" />
              <span>Performance &amp; I/O Controls</span>
            </div>
            <div className="grid grid-cols-2 gap-3 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
              <label className="block">
                <span className="mb-1 block font-medium text-neutral-200">
                  Bandwidth Throttle (Token-Bucket)
                </span>
                <select
                  disabled={disabled}
                  value={draftThrottle}
                  onChange={(e) => setDraftThrottle(Number(e.target.value) || 0)}
                  className="w-full cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1.5 pl-2.5 pr-8 text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <option value={0}>Unlimited</option>
                  <option value={100}>100 MB/s</option>
                  <option value={50}>50 MB/s</option>
                  <option value={20}>20 MB/s</option>
                  <option value={10}>10 MB/s</option>
                  <option value={5}>5 MB/s</option>
                </select>
              </label>

              <label className="block">
                <span className="mb-1 block font-medium text-neutral-200">
                  Copy Concurrency (HDD vs SSD)
                </span>
                <select
                  disabled={disabled}
                  value={draftWorkers}
                  onChange={(e) => setDraftWorkers(Number(e.target.value) || 0)}
                  className="w-full cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] py-1.5 pl-2.5 pr-8 text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50"
                >
                  <option value={0}>Auto (1 HDD / 3 SSD)</option>
                  <option value={1}>1 Worker (Sequential)</option>
                  <option value={2}>2 Parallel Workers</option>
                  <option value={4}>4 Parallel Workers</option>
                </select>
              </label>
            </div>
          </div>

          {/* Section 5: Zero-Knowledge Vault Encryption */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Lock className="h-3.5 w-3.5 text-violet-400" />
              <span>Zero-Knowledge Vault Encryption (ChaCha20-Poly1305 + Argon2id)</span>
            </div>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
              <p className="text-[11px] text-neutral-400">
                Leave empty for unencrypted backups. Enter a passphrase to encrypt files as{" "}
                <code className="text-neutral-300">*.brosync.enc</code> with automatic{" "}
                <code className="text-neutral-300">.brosync.vault.check</code> passphrase canary
                verification so mismatched keys are rejected before copying.
              </p>
              <div className="flex items-center gap-2">
                <input
                  type="password"
                  disabled={disabled}
                  value={draftPassphrase}
                  onChange={(e) => setDraftPassphrase(e.target.value)}
                  placeholder="Optional vault passphrase (session only)..."
                  className="flex-1 rounded-md border border-neutral-800 bg-[var(--bg-input)] px-3 py-1.5 text-xs text-neutral-100 placeholder-neutral-600 focus:border-violet-400 focus:outline-none"
                />
                <button
                  type="button"
                  disabled={disabled || decrypting || !draftPassphrase.trim()}
                  onClick={() => void handleDecryptVaultFolder()}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-md border border-neutral-700 bg-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-200 hover:bg-neutral-700 disabled:opacity-40"
                >
                  <Unlock className="h-3.5 w-3.5 text-violet-400" />
                  {decrypting ? "Decrypting..." : "Decrypt Vault..."}
                </button>
              </div>
              {decryptFeedback && (
                <div
                  className={`text-[11px] ${
                    decryptFeedback.type === "error" ? "text-rose-300" : "text-emerald-300"
                  }`}
                >
                  {decryptFeedback.text}
                </div>
              )}
            </div>
          </div>

          {/* Section 6: Ignore Rules & Presets */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Filter className="h-3.5 w-3.5" />
              <span>Ignore Rules &amp; Presets</span>
            </div>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
              <label className="flex cursor-pointer items-center gap-2 text-[11px] text-neutral-200">
                <input
                  type="checkbox"
                  checked={draftRespectIgnore}
                  disabled={disabled}
                  onChange={(e) => setDraftRespectIgnore(e.target.checked)}
                  className="h-3.5 w-3.5 accent-neutral-200"
                />
                <span>
                  Automatically respect{" "}
                  <code className="text-neutral-300">.brosyncignore</code> &amp;{" "}
                  <code className="text-neutral-300">.gitignore</code> files inside scanned folders
                </span>
              </label>

              {presets.length > 0 && (
                <div className="border-t border-neutral-800/80 pt-2">
                  <div className="mb-1.5 flex items-center gap-1 text-[11px] text-neutral-400">
                    <Sparkles className="h-3 w-3 text-amber-400" />
                    Quick-add presets:
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {presets.map((preset) => (
                      <button
                        key={preset.id}
                        type="button"
                        disabled={disabled}
                        onClick={() => applyIgnorePreset(preset)}
                        title={preset.patterns.join(", ")}
                        className="rounded-md border border-neutral-700 bg-neutral-900 px-2 py-1 text-[11px] font-medium text-neutral-200 hover:border-neutral-500 hover:bg-neutral-800 disabled:opacity-40"
                      >
                        + {preset.label}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              <div className="border-t border-neutral-800/80 pt-2">
                <div className="mb-1.5 text-[11px] text-neutral-400">
                  Built-in defaults (always active):
                </div>
                <div className="flex flex-wrap gap-1">
                  {defaultIgnorePatterns.map((pat) => (
                    <span
                      key={pat}
                      className="rounded border border-neutral-800 bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[10px] text-neutral-300"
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
                  className="w-full rounded-md border border-neutral-800 bg-[var(--bg-input)] p-2 font-mono text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none"
                />
              </div>
            </div>
          </div>

          {/* Section 7: About & Diagnostic Logs */}
          <div className="space-y-2 rounded-lg border border-neutral-800 bg-[var(--bg-header)] px-3.5 py-2.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2.5">
                <BroSyncLogo className="h-7 w-7" />
                <div className="font-semibold text-neutral-100">BroSync</div>
              </div>
              <span className="rounded border border-neutral-800 bg-[var(--bg-surface)] px-2 py-0.5 font-mono text-[10px] text-neutral-300">
                v1.3.0
              </span>
            </div>
            <div className="truncate border-t border-neutral-800/80 pt-2 font-mono text-[10px] text-neutral-500">
              Logs: <span className="text-neutral-400">{logsPath}</span>
            </div>
          </div>
        </div>

        {/* Footer */}
        <div className="flex justify-end gap-2 border-t border-neutral-800 bg-[var(--bg-header)] px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border border-neutral-800 bg-neutral-900 px-3.5 py-1.5 text-xs font-medium text-neutral-300 hover:bg-neutral-800 hover:text-neutral-50"
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={handleSaveAndClose}
            className="rounded-md bg-neutral-100 px-4 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-neutral-50"
          >
            Save Settings
          </button>
        </div>
      </div>
    </div>
  );
}
