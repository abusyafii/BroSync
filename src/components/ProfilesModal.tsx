import { useEffect, useState } from "react";
import {
  ArchiveRestore,
  Bell,
  Bookmark,
  CheckCircle2,
  Clock,
  Gauge,
  HardDrive,
  KeyRound,
  Layers,
  Pencil,
  Play,
  Plus,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { formatDate } from "../lib/format";
import {
  deleteProfilePassphrase,
  getIgnorePresets,
  isKeyringAvailable,
  storeProfilePassphrase,
} from "../lib/tauri";
import type {
  BackupProfile,
  CompareMethod,
  IgnorePreset,
  ResolvedProfile,
  ScheduleAction,
  SymlinkPolicy,
  SyncMode,
} from "../types/brosync";

interface ProfilesModalProps {
  open: boolean;
  profiles: ResolvedProfile[];
  activeProfileId: string | null;
  currentSource: string;
  currentDest: string;
  currentMode: SyncMode;
  currentCompare: CompareMethod;
  currentIgnorePatterns: string[];
  currentUseTrash: boolean;
  currentVerifyAfterCopy: boolean;
  currentArchiveBeforeOverwrite: boolean;
  currentDetectMoves: boolean;
  currentThrottleMbPerSec: number;
  currentRespectIgnoreFiles: boolean;
  currentSyncEmptyDirs: boolean;
  currentSymlinkPolicy: SymlinkPolicy;
  disabled: boolean;
  onSaveProfile: (profile: BackupProfile) => Promise<ResolvedProfile>;
  onDeleteProfile: (id: string) => Promise<void>;
  onLoadProfile: (resolved: ResolvedProfile, autoScan: boolean) => void;
  onRunBatchOnline: (onlineProfiles: ResolvedProfile[]) => void;
  onClose: () => void;
}

export function ProfilesModal({
  open,
  profiles,
  activeProfileId,
  currentSource,
  currentDest,
  currentMode,
  currentCompare,
  currentIgnorePatterns,
  currentUseTrash,
  currentVerifyAfterCopy,
  currentArchiveBeforeOverwrite,
  currentDetectMoves,
  currentThrottleMbPerSec,
  currentRespectIgnoreFiles,
  currentSyncEmptyDirs,
  currentSymlinkPolicy,
  disabled,
  onSaveProfile,
  onDeleteProfile,
  onLoadProfile,
  onRunBatchOnline,
  onClose,
}: ProfilesModalProps) {
  const [name, setName] = useState("");
  const [autoPrompt, setAutoPrompt] = useState(true);
  const [verifyCopy, setVerifyCopy] = useState(currentVerifyAfterCopy);
  const [scheduleHours, setScheduleHours] = useState<number>(0);
  const [scheduleAction, setScheduleAction] = useState<ScheduleAction>("remindOnly");
  const [saving, setSaving] = useState(false);
  const [keyringReady, setKeyringReady] = useState(false);
  const [ignorePresets, setIgnorePresets] = useState<IgnorePreset[]>([]);

  // In-place editor state
  const [editing, setEditing] = useState<BackupProfile | null>(null);
  const [editIgnoreText, setEditIgnoreText] = useState("");
  const [editKeyringPass, setEditKeyringPass] = useState("");
  const [editNotice, setEditNotice] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setVerifyCopy(currentVerifyAfterCopy);
      setEditing(null);
      setEditNotice(null);
      void isKeyringAvailable().then(setKeyringReady);
      void getIgnorePresets().then(setIgnorePresets);
    }
  }, [open, currentVerifyAfterCopy]);

  if (!open) return null;

  const onlineProfiles = profiles.filter((p) => p.driveOnline);

  const canSaveCurrent =
    name.trim().length > 0 &&
    currentSource.trim().length > 0 &&
    currentDest.trim().length > 0;

  const handleCreate = async () => {
    if (!canSaveCurrent || saving) return;
    setSaving(true);
    try {
      await onSaveProfile({
        id: "",
        name: name.trim(),
        sourcePath: currentSource.trim(),
        targetDriveUuid: null,
        targetDriveLabel: null,
        targetRelativeDir: "",
        fallbackDestPath: currentDest.trim(),
        syncMode: currentMode,
        compareMethod: currentCompare,
        ignorePatterns: currentIgnorePatterns,
        useTrash: currentUseTrash,
        verifyAfterCopy: verifyCopy,
        autoPromptOnConnect: autoPrompt,
        lastSyncedAt: null,
        archiveBeforeOverwrite: currentArchiveBeforeOverwrite,
        detectMoves: currentDetectMoves,
        maxBytesPerSec:
          currentThrottleMbPerSec > 0 ? currentThrottleMbPerSec * 1024 * 1024 : null,
        autoSyncIntervalHours: scheduleHours > 0 ? scheduleHours : null,
        scheduleAction,
        respectIgnoreFiles: currentRespectIgnoreFiles,
        syncEmptyDirs: currentSyncEmptyDirs,
        symlinkPolicy: currentSymlinkPolicy,
        useKeyring: false,
        preSyncHook: null,
        postSyncHook: null,
      });
      setName("");
    } finally {
      setSaving(false);
    }
  };

  const startEdit = (p: BackupProfile) => {
    setEditing({ ...p });
    setEditIgnoreText(p.ignorePatterns.join("\n"));
    setEditKeyringPass("");
    setEditNotice(null);
  };

  const handleSaveEdit = async () => {
    if (!editing || saving) return;
    setSaving(true);
    setEditNotice(null);
    try {
      const parsedIgnore = editIgnoreText
        .split("\n")
        .map((s) => s.trim())
        .filter((s) => s.length > 0);
      const updated: BackupProfile = {
        ...editing,
        name: editing.name.trim() || "Untitled Profile",
        ignorePatterns: parsedIgnore,
        preSyncHook: editing.preSyncHook?.trim() || null,
        postSyncHook: editing.postSyncHook?.trim() || null,
      };
      const saved = await onSaveProfile(updated);
      if (updated.useKeyring && editKeyringPass.trim()) {
        await storeProfilePassphrase(saved.profile.id, editKeyringPass.trim());
      } else if (!updated.useKeyring) {
        await deleteProfilePassphrase(saved.profile.id);
      }
      setEditing(null);
      setEditKeyringPass("");
    } catch (err) {
      setEditNotice(typeof err === "string" ? err : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Bookmark className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">Saved Backup Profiles</h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {profiles.length}
            </span>
          </div>
          <div className="flex items-center gap-2">
            {onlineProfiles.length >= 2 && (
              <button
                type="button"
                disabled={disabled}
                onClick={() => onRunBatchOnline(onlineProfiles)}
                title="Scan and back up all currently online profiles sequentially"
                className="inline-flex items-center gap-1.5 rounded-md border border-emerald-500/40 bg-emerald-500/15 px-2.5 py-1 text-[11px] font-semibold text-emerald-200 hover:bg-emerald-500/25 disabled:opacity-40"
              >
                <Layers className="h-3.5 w-3.5" />
                Sync All Online ({onlineProfiles.length})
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

        {/* Body */}
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4 text-xs">
          {/* In-Place Profile Editor Drawer */}
          {editing && (
            <div className="space-y-3 rounded-lg border border-sky-500/40 bg-[var(--bg-header)] p-3.5">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-sky-300">
                  <Pencil className="h-3.5 w-3.5" />
                  <span>Edit Profile: {editing.name}</span>
                </div>
                <button
                  type="button"
                  onClick={() => setEditing(null)}
                  className="text-neutral-400 hover:text-neutral-50"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>

              {editNotice && (
                <div className="rounded border border-rose-500/35 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-200">
                  {editNotice}
                </div>
              )}

              <div className="grid grid-cols-2 gap-2.5">
                <label className="col-span-2 block">
                  <span className="text-[10px] text-neutral-400">Profile Name</span>
                  <input
                    type="text"
                    value={editing.name}
                    onChange={(e) => setEditing({ ...editing, name: e.target.value })}
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2.5 py-1.5 text-xs text-neutral-100 focus:border-neutral-400 focus:outline-none"
                  />
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Source Path</span>
                  <input
                    type="text"
                    value={editing.sourcePath}
                    onChange={(e) => setEditing({ ...editing, sourcePath: e.target.value })}
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2.5 py-1.5 font-mono text-[11px] text-neutral-100 focus:border-neutral-400 focus:outline-none"
                  />
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Destination Path</span>
                  <input
                    type="text"
                    value={editing.fallbackDestPath}
                    onChange={(e) =>
                      setEditing({ ...editing, fallbackDestPath: e.target.value })
                    }
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2.5 py-1.5 font-mono text-[11px] text-neutral-100 focus:border-neutral-400 focus:outline-none"
                  />
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Sync Mode</span>
                  <select
                    value={editing.syncMode}
                    onChange={(e) =>
                      setEditing({ ...editing, syncMode: e.target.value as SyncMode })
                    }
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 text-xs text-neutral-100"
                  >
                    <option value="safeCopy">Safe Copy</option>
                    <option value="mirror">Mirror</option>
                  </select>
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Compare Method</span>
                  <select
                    value={editing.compareMethod}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        compareMethod: e.target.value as CompareMethod,
                      })
                    }
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 text-xs text-neutral-100"
                  >
                    <option value="fastMetadata">Fast (Metadata)</option>
                    <option value="sizeOnly">Size Only (MTP)</option>
                    <option value="contentHash">Deep (BLAKE3)</option>
                  </select>
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Schedule Interval</span>
                  <select
                    value={editing.autoSyncIntervalHours ?? 0}
                    onChange={(e) => {
                      const v = Number(e.target.value) || 0;
                      setEditing({
                        ...editing,
                        autoSyncIntervalHours: v > 0 ? v : null,
                      });
                    }}
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 text-xs text-neutral-100"
                  >
                    <option value={0}>Manual</option>
                    <option value={6}>Every 6h</option>
                    <option value={12}>Every 12h</option>
                    <option value={24}>Every 24h</option>
                  </select>
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">When Schedule Is Due</span>
                  <select
                    value={editing.scheduleAction}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        scheduleAction: e.target.value as ScheduleAction,
                      })
                    }
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 text-xs text-neutral-100"
                  >
                    <option value="remindOnly">Remind Only (Notification)</option>
                    <option value="autoRunSafeCopy">Auto-Run Safe Copy in Background</option>
                  </select>
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Symlink Policy</span>
                  <select
                    value={editing.symlinkPolicy}
                    onChange={(e) =>
                      setEditing({
                        ...editing,
                        symlinkPolicy: e.target.value as SymlinkPolicy,
                      })
                    }
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 text-xs text-neutral-100"
                  >
                    <option value="skip">Skip (Default)</option>
                    <option value="follow">Follow Target</option>
                    <option value="preserve">Preserve Symlink (POSIX)</option>
                  </select>
                </label>

                <label className="block">
                  <span className="text-[10px] text-neutral-400">Throttle (MB/s, 0 = ∞)</span>
                  <input
                    type="number"
                    min={0}
                    max={1000}
                    value={
                      editing.maxBytesPerSec
                        ? Math.round(editing.maxBytesPerSec / (1024 * 1024))
                        : 0
                    }
                    onChange={(e) => {
                      const mb = Math.max(0, Number(e.target.value) || 0);
                      setEditing({
                        ...editing,
                        maxBytesPerSec: mb > 0 ? mb * 1024 * 1024 : null,
                      });
                    }}
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1.5 font-mono text-xs text-neutral-100"
                  />
                </label>
              </div>

              <div className="flex flex-wrap gap-3 text-[11px] text-neutral-300">
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.autoPromptOnConnect}
                    onChange={(e) =>
                      setEditing({ ...editing, autoPromptOnConnect: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Auto-prompt on USB connect
                </label>
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.verifyAfterCopy}
                    onChange={(e) =>
                      setEditing({ ...editing, verifyAfterCopy: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Verify BLAKE3
                </label>
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.archiveBeforeOverwrite}
                    onChange={(e) =>
                      setEditing({ ...editing, archiveBeforeOverwrite: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Archive versions
                </label>
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.detectMoves}
                    onChange={(e) =>
                      setEditing({ ...editing, detectMoves: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Detect moves
                </label>
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.respectIgnoreFiles}
                    onChange={(e) =>
                      setEditing({ ...editing, respectIgnoreFiles: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Respect .brosyncignore/.gitignore
                </label>
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={editing.syncEmptyDirs}
                    onChange={(e) =>
                      setEditing({ ...editing, syncEmptyDirs: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  Sync empty dirs
                </label>
              </div>

              {/* Optional OS Keyring Vault Passphrase */}
              <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2.5">
                <label className="flex cursor-pointer items-center gap-2 text-[11px] text-neutral-200">
                  <input
                    type="checkbox"
                    disabled={!keyringReady}
                    checked={editing.useKeyring}
                    onChange={(e) =>
                      setEditing({ ...editing, useKeyring: e.target.checked })
                    }
                    className="h-3.5 w-3.5 accent-violet-400"
                  />
                  <KeyRound className="h-3.5 w-3.5 text-violet-400" />
                  <span>
                    Store encrypted vault passphrase in OS Keyring{" "}
                    {!keyringReady && (
                      <span className="text-neutral-500">
                        (install <code className="text-neutral-400">libsecret-tools</code>)
                      </span>
                    )}
                  </span>
                </label>
                {editing.useKeyring && keyringReady && (
                  <input
                    type="password"
                    value={editKeyringPass}
                    onChange={(e) => setEditKeyringPass(e.target.value)}
                    placeholder="Enter new vault passphrase to store in keyring (leave blank to keep existing)..."
                    className="mt-2 w-full rounded border border-neutral-800 bg-[var(--bg-header)] px-2.5 py-1 text-xs text-neutral-100 placeholder-neutral-600 focus:border-violet-400 focus:outline-none"
                  />
                )}
              </div>

              <div className="grid grid-cols-2 gap-2.5">
                <label className="block">
                  <span className="text-[10px] text-neutral-400">
                    Pre-Sync Hook (optional shell cmd)
                  </span>
                  <input
                    type="text"
                    value={editing.preSyncHook ?? ""}
                    onChange={(e) =>
                      setEditing({ ...editing, preSyncHook: e.target.value || null })
                    }
                    placeholder="e.g. echo starting"
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1 font-mono text-[11px] text-neutral-100 placeholder-neutral-600"
                  />
                </label>
                <label className="block">
                  <span className="text-[10px] text-neutral-400">
                    Post-Sync Hook (optional shell cmd)
                  </span>
                  <input
                    type="text"
                    value={editing.postSyncHook ?? ""}
                    onChange={(e) =>
                      setEditing({ ...editing, postSyncHook: e.target.value || null })
                    }
                    placeholder="e.g. notify-send Done"
                    className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] px-2 py-1 font-mono text-[11px] text-neutral-100 placeholder-neutral-600"
                  />
                </label>
              </div>

              <label className="block">
                <span className="text-[10px] text-neutral-400">
                  Custom Ignore Patterns (one per line)
                </span>
                {ignorePresets.length > 0 && (
                  <div className="my-1.5 flex flex-wrap items-center gap-1">
                    <Sparkles className="h-3 w-3 text-amber-400" />
                    {ignorePresets.map((preset) => (
                      <button
                        key={preset.id}
                        type="button"
                        onClick={() => {
                          const existing = editIgnoreText
                            .split("\n")
                            .map((s) => s.trim())
                            .filter((s) => s.length > 0);
                          setEditIgnoreText(
                            Array.from(new Set([...existing, ...preset.patterns])).join("\n"),
                          );
                        }}
                        title={preset.patterns.join(", ")}
                        className="rounded border border-neutral-700 bg-neutral-900 px-1.5 py-0.5 text-[10px] text-neutral-300 hover:border-neutral-500 hover:text-neutral-50"
                      >
                        + {preset.label}
                      </button>
                    ))}
                  </div>
                )}
                <textarea
                  rows={3}
                  value={editIgnoreText}
                  onChange={(e) => setEditIgnoreText(e.target.value)}
                  className="mt-0.5 w-full rounded border border-neutral-800 bg-[var(--bg-input)] p-2 font-mono text-[11px] text-neutral-100"
                />
              </label>

              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setEditing(null)}
                  className="rounded-md border border-neutral-800 bg-neutral-900 px-3 py-1.5 text-xs text-neutral-300 hover:bg-neutral-800"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  disabled={saving}
                  onClick={() => void handleSaveEdit()}
                  className="rounded-md bg-neutral-100 px-3.5 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-neutral-50 disabled:opacity-40"
                >
                  {saving ? "Saving..." : "Update Profile"}
                </button>
              </div>
            </div>
          )}

          {/* Save Current Setup Form */}
          <div className="rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3.5">
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Plus className="h-3.5 w-3.5" />
              <span>Save Current Setup as Profile</span>
            </div>

            {currentSource && currentDest ? (
              <>
                <div className="mb-2.5 space-y-0.5 rounded border border-neutral-800/80 bg-[var(--bg-input)] px-2.5 py-1.5 font-mono text-[11px] text-neutral-400">
                  <div className="truncate">
                    <span className="text-neutral-500">Src:</span> {currentSource}
                  </div>
                  <div className="truncate">
                    <span className="text-neutral-500">Dst:</span> {currentDest}
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <input
                    type="text"
                    value={name}
                    disabled={disabled || saving}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="e.g. Work Projects -> WD Passport 2TB"
                    className="flex-1 rounded-md border border-neutral-800 bg-[var(--bg-input)] px-3 py-1.5 text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={!canSaveCurrent || disabled || saving}
                    onClick={() => void handleCreate()}
                    className="rounded-md bg-neutral-100 px-3.5 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-neutral-50 disabled:opacity-40"
                  >
                    {saving ? "Saving..." : "Save Profile"}
                  </button>
                </div>

                <div className="mt-2.5 flex flex-wrap items-center gap-3 text-[11px] text-neutral-300">
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={autoPrompt}
                      onChange={(e) => setAutoPrompt(e.target.checked)}
                      className="h-3.5 w-3.5 accent-neutral-200"
                    />
                    <Bell className="h-3 w-3 text-neutral-400" />
                    Auto-prompt on USB connect
                  </label>

                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={verifyCopy}
                      onChange={(e) => setVerifyCopy(e.target.checked)}
                      className="h-3.5 w-3.5 accent-neutral-200"
                    />
                    <ShieldCheck className="h-3 w-3 text-emerald-400" />
                    Verify BLAKE3
                  </label>

                  <label className="inline-flex items-center gap-1.5">
                    <span className="text-neutral-400">Schedule:</span>
                    <select
                      value={scheduleHours}
                      onChange={(e) => setScheduleHours(Number(e.target.value) || 0)}
                      className="cursor-pointer rounded border border-neutral-800 bg-[var(--bg-input)] py-0.5 pl-2 pr-7 text-[11px] text-neutral-200 focus:border-neutral-400 focus:outline-none"
                    >
                      <option value={0}>Manual</option>
                      <option value={6}>Every 6h</option>
                      <option value={12}>Every 12h</option>
                      <option value={24}>Every 24h</option>
                    </select>
                  </label>

                  {scheduleHours > 0 && (
                    <select
                      value={scheduleAction}
                      onChange={(e) => setScheduleAction(e.target.value as ScheduleAction)}
                      className="cursor-pointer rounded border border-neutral-800 bg-[var(--bg-input)] py-0.5 pl-2 pr-7 text-[11px] text-neutral-200 focus:border-neutral-400 focus:outline-none"
                    >
                      <option value="remindOnly">Remind Only</option>
                      <option value="autoRunSafeCopy">Auto-Run Safe Copy</option>
                    </select>
                  )}
                </div>
              </>
            ) : (
              <p className="text-neutral-500">
                Select both Source and Destination paths in the bottom split panel first to save a
                reusable profile (drive partition UUID is automatically captured).
              </p>
            )}
          </div>

          {/* Saved Profiles List */}
          <div>
            <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              Your Profiles
            </div>

            {profiles.length === 0 ? (
              <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-6 text-center text-neutral-500">
                No saved profiles yet. Save a profile above for one-click daily backups.
              </div>
            ) : (
              <div className="space-y-2">
                {profiles.map((item) => {
                  const p = item.profile;
                  const isActive = p.id === activeProfileId;
                  return (
                    <div
                      key={p.id}
                      className={`rounded-lg border p-3 transition-colors ${
                        isActive
                          ? "border-neutral-400 bg-[var(--bg-surface)]"
                          : "border-neutral-800 bg-[var(--bg-header)]"
                      }`}
                    >
                      <div className="flex items-start justify-between gap-3">
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-semibold text-neutral-100">{p.name}</span>
                            <span
                              className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                                item.driveOnline
                                  ? "bg-emerald-500/15 text-emerald-300"
                                  : "bg-neutral-800 text-neutral-400"
                              }`}
                            >
                              <span
                                className={`h-1.5 w-1.5 rounded-full ${
                                  item.driveOnline ? "bg-emerald-400" : "bg-neutral-500"
                                }`}
                              />
                              {item.driveOnline ? "Online" : "Drive Offline"}
                            </span>
                            <span
                              className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                                p.syncMode === "mirror"
                                  ? "bg-rose-500/15 text-rose-300"
                                  : "bg-emerald-500/15 text-emerald-300"
                              }`}
                            >
                              {p.syncMode === "mirror" ? "Mirror" : "Safe Copy"}
                            </span>
                            {p.verifyAfterCopy && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-neutral-300">
                                <CheckCircle2 className="h-2.5 w-2.5 text-emerald-400" />
                                Verify
                              </span>
                            )}
                            {p.useKeyring && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-violet-500/15 px-1.5 py-0.5 text-[10px] text-violet-300">
                                <KeyRound className="h-2.5 w-2.5" />
                                Keyring
                              </span>
                            )}
                            {p.archiveBeforeOverwrite && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-cyan-300">
                                <ArchiveRestore className="h-2.5 w-2.5" />
                                Archive
                              </span>
                            )}
                            {p.maxBytesPerSec && p.maxBytesPerSec > 0 && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-amber-300">
                                <Gauge className="h-2.5 w-2.5" />
                                {Math.round(p.maxBytesPerSec / (1024 * 1024))} MB/s
                              </span>
                            )}
                            {p.autoSyncIntervalHours && p.autoSyncIntervalHours > 0 && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-neutral-300">
                                <Clock className="h-2.5 w-2.5 text-neutral-400" />
                                Every {p.autoSyncIntervalHours}h
                                {p.scheduleAction === "autoRunSafeCopy" ? " (Auto)" : ""}
                              </span>
                            )}
                          </div>

                          <div className="mt-1.5 space-y-0.5 font-mono text-[11px] text-neutral-400">
                            <div className="truncate">
                              <span className="text-neutral-500">From:</span> {p.sourcePath}
                            </div>
                            <div className="truncate">
                              <span className="text-neutral-500">To:</span>{" "}
                              {item.resolvedDestPath}
                            </div>
                          </div>

                          <div className="mt-1.5 flex flex-wrap items-center gap-3 text-[10px] text-neutral-500">
                            {p.targetDriveUuid && (
                              <span className="inline-flex items-center gap-1">
                                <HardDrive className="h-3 w-3" />
                                UUID: <code className="text-neutral-400">{p.targetDriveUuid}</code>
                              </span>
                            )}
                            <span>
                              Last synced:{" "}
                              {p.lastSyncedAt ? formatDate(p.lastSyncedAt) : "Never"}
                            </span>
                          </div>
                        </div>

                        <div className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => startEdit(p)}
                            title="Edit profile settings"
                            className="rounded-md border border-neutral-800 bg-[var(--bg-header)] p-1.5 text-neutral-400 hover:border-neutral-600 hover:text-neutral-50 disabled:opacity-40"
                          >
                            <Pencil className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => onLoadProfile(item, false)}
                            className="rounded-md border border-neutral-700 bg-neutral-800 px-2.5 py-1.5 text-[11px] font-medium text-neutral-200 hover:bg-neutral-700 disabled:opacity-40"
                          >
                            Load
                          </button>
                          <button
                            type="button"
                            disabled={disabled || !item.driveOnline}
                            onClick={() => onLoadProfile(item, true)}
                            title={
                              item.driveOnline
                                ? "Load profile and immediately scan"
                                : "Connect target drive to scan"
                            }
                            className="inline-flex items-center gap-1 rounded-md bg-neutral-100 px-2.5 py-1.5 text-[11px] font-semibold text-neutral-950 hover:bg-neutral-50 disabled:opacity-35"
                          >
                            <Play className="h-3 w-3 fill-current" />
                            Load &amp; Scan
                          </button>
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => void onDeleteProfile(p.id)}
                            title="Delete profile"
                            className="rounded-md border border-neutral-800 bg-[var(--bg-header)] p-1.5 text-neutral-500 hover:border-rose-500/40 hover:text-rose-400 disabled:opacity-40"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
