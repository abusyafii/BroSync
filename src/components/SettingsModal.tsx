import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArchiveRestore,
  Cpu,
  Filter,
  Gauge,
  Lock,
  MoveRight,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Trash2,
  Unlock,
  X,
  Zap,
} from "lucide-react";
import { BroSyncLogo } from "./BroSyncLogo";
import { decryptVaultPath, pickFolder } from "../lib/tauri";
import type { CompareMethod, SyncMode } from "../types/brosync";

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
  onEncryptPassphraseChange,
  onCustomIgnoreChange,
  onClose,
}: SettingsModalProps) {
  const [draftIgnore, setDraftIgnore] = useState(customIgnorePatterns.join("\n"));
  const [decryptFeedback, setDecryptFeedback] = useState<string | null>(null);
  const [decrypting, setDecrypting] = useState(false);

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

  const handleDecryptVaultFolder = async () => {
    if (!encryptPassphrase.trim()) {
      setDecryptFeedback("Enter your vault passphrase above before decrypting.");
      return;
    }
    const vaultDir = await pickFolder("Select Encrypted Vault Folder (.brosync.enc files)");
    if (!vaultDir) return;
    const outDir = await pickFolder("Select Output Folder for Decrypted Files");
    if (!outDir) return;

    setDecrypting(true);
    setDecryptFeedback(null);
    try {
      const count = await decryptVaultPath(vaultDir, outDir, encryptPassphrase);
      setDecryptFeedback(`Decrypted ${count} file(s) into ${outDir}`);
    } catch (err) {
      setDecryptFeedback(`Decryption failed: ${typeof err === "string" ? err : String(err)}`);
    } finally {
      setDecrypting(false);
    }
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

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={verifyAfterCopy}
                  disabled={disabled}
                  onChange={(e) => onVerifyAfterCopyChange(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
                    Verify copied files with BLAKE3 read-back
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Re-reads each copied file from the destination drive after flush and compares
                    BLAKE3 checksums to catch faulty USB cables or dying flash storage.
                  </div>
                </div>
              </label>

              <label className="flex cursor-pointer items-start gap-2.5 border-t border-neutral-800/80 pt-2.5">
                <input
                  type="checkbox"
                  checked={detectMoves}
                  disabled={disabled}
                  onChange={(e) => onDetectMovesChange(e.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                />
                <div>
                  <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                    <MoveRight className="h-3.5 w-3.5 text-cyan-400" />
                    Smart Move &amp; Rename Detection
                  </div>
                  <div className="text-[11px] text-neutral-400">
                    Detects reorganized folders/files via two-stage BLAKE3 fingerprinting and uses
                    instant <code className="text-neutral-300">fs::rename</code> on the drive
                    instead of re-copying gigabytes.
                  </div>
                </div>
              </label>

              <div className="border-t border-neutral-800/80 pt-2.5">
                <label className="flex cursor-pointer items-start gap-2.5">
                  <input
                    type="checkbox"
                    checked={archiveBeforeOverwrite}
                    disabled={disabled}
                    onChange={(e) => onArchiveBeforeOverwriteChange(e.target.checked)}
                    className="mt-0.5 h-4 w-4 rounded border-neutral-600 bg-neutral-900 accent-neutral-200"
                  />
                  <div>
                    <div className="flex items-center gap-1.5 font-medium text-neutral-100">
                      <ArchiveRestore className="h-3.5 w-3.5 text-cyan-400" />
                      Archive replaced/deleted files (_BroSync_Archive)
                    </div>
                    <div className="text-[11px] text-neutral-400">
                      Moves previous versions into{" "}
                      <code className="text-neutral-300">_BroSync_Archive/&lt;timestamp&gt;/</code>{" "}
                      before overwriting or deleting so you can restore anytime.
                    </div>
                  </div>
                </label>

                {archiveBeforeOverwrite && (
                  <div className="mt-2.5 grid grid-cols-3 gap-2 pl-6">
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Keep last versions</span>
                      <input
                        type="number"
                        min={1}
                        max={100}
                        value={archiveMaxVersions}
                        onChange={(e) =>
                          onArchiveRetentionChange(
                            Math.max(1, Number(e.target.value) || 5),
                            archiveMaxAgeDays,
                            archiveMaxGb,
                          )
                        }
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[#0A0A0A] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Keep for days</span>
                      <input
                        type="number"
                        min={1}
                        max={3650}
                        value={archiveMaxAgeDays}
                        onChange={(e) =>
                          onArchiveRetentionChange(
                            archiveMaxVersions,
                            Math.max(1, Number(e.target.value) || 30),
                            archiveMaxGb,
                          )
                        }
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[#0A0A0A] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                    <label className="block">
                      <span className="text-[10px] text-neutral-400">Max archive (GB)</span>
                      <input
                        type="number"
                        min={1}
                        max={1000}
                        value={archiveMaxGb}
                        onChange={(e) =>
                          onArchiveRetentionChange(
                            archiveMaxVersions,
                            archiveMaxAgeDays,
                            Math.max(1, Number(e.target.value) || 10),
                          )
                        }
                        className="mt-0.5 w-full rounded border border-neutral-800 bg-[#0A0A0A] px-2 py-1 font-mono text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                      />
                    </label>
                  </div>
                )}
              </div>
            </div>
          </div>

          {/* Section 3: Performance & I/O Controls */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Gauge className="h-3.5 w-3.5" />
              <span>Performance &amp; I/O Controls</span>
            </div>
            <div className="grid grid-cols-2 gap-3 rounded-lg border border-neutral-800 bg-[#101010] p-3">
              <label className="block">
                <span className="mb-1 block font-medium text-neutral-200">
                  Bandwidth Throttle (Token-Bucket)
                </span>
                <select
                  disabled={disabled}
                  value={throttleMbPerSec}
                  onChange={(e) => onThrottleChange(Number(e.target.value) || 0)}
                  className="w-full rounded-md border border-neutral-800 bg-[#0A0A0A] px-2.5 py-1.5 text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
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
                  value={parallelWorkers}
                  onChange={(e) => onParallelWorkersChange(Number(e.target.value) || 0)}
                  className="w-full rounded-md border border-neutral-800 bg-[#0A0A0A] px-2.5 py-1.5 text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                >
                  <option value={0}>Auto (1 HDD / 3 SSD)</option>
                  <option value={1}>1 Worker (Sequential)</option>
                  <option value={2}>2 Parallel Workers</option>
                  <option value={4}>4 Parallel Workers</option>
                </select>
              </label>
            </div>
          </div>

          {/* Section 4: Zero-Knowledge Vault Encryption */}
          <div>
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Lock className="h-3.5 w-3.5 text-violet-400" />
              <span>Zero-Knowledge Vault Encryption (ChaCha20-Poly1305 + Argon2id)</span>
            </div>
            <div className="space-y-2.5 rounded-lg border border-neutral-800 bg-[#101010] p-3">
              <p className="text-[11px] text-neutral-400">
                Leave empty for normal unencrypted backups. Enter a session passphrase to encrypt
                copied files as <code className="text-neutral-300">*.brosync.enc</code> (kept in
                memory only, never saved to disk; decryptable via GUI or{" "}
                <code className="text-neutral-300">brosync-cli decrypt</code>).
              </p>
              <div className="flex items-center gap-2">
                <input
                  type="password"
                  disabled={disabled}
                  value={encryptPassphrase}
                  onChange={(e) => onEncryptPassphraseChange(e.target.value)}
                  placeholder="Optional vault passphrase (session only)..."
                  className="flex-1 rounded-md border border-neutral-800 bg-[#0A0A0A] px-3 py-1.5 text-xs text-neutral-100 placeholder-neutral-600 focus:border-violet-400 focus:outline-none"
                />
                <button
                  type="button"
                  disabled={disabled || decrypting || !encryptPassphrase.trim()}
                  onClick={() => void handleDecryptVaultFolder()}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-md border border-neutral-700 bg-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-200 hover:bg-neutral-700 disabled:opacity-40"
                >
                  <Unlock className="h-3.5 w-3.5 text-violet-400" />
                  {decrypting ? "Decrypting..." : "Decrypt Vault..."}
                </button>
              </div>
              {decryptFeedback && (
                <div className="text-[11px] text-emerald-300">{decryptFeedback}</div>
              )}
            </div>
          </div>

          {/* Section 5: Ignore Rules */}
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

          {/* Section 4: About & Diagnostic Logs */}
          <div className="space-y-2 rounded-lg border border-neutral-800 bg-[#101010] px-3.5 py-2.5">
            <div className="flex items-center justify-between">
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
                v1.0.0
              </span>
            </div>
            <div className="truncate border-t border-neutral-800/80 pt-2 font-mono text-[10px] text-neutral-500">
              Logs: <span className="text-neutral-400">{logsPath}</span>
            </div>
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
