import { useEffect, useState } from "react";
import {
  ArchiveRestore,
  Bell,
  Bookmark,
  CheckCircle2,
  Clock,
  Gauge,
  HardDrive,
  Play,
  Plus,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { formatDate } from "../lib/format";
import type {
  BackupProfile,
  CompareMethod,
  ResolvedProfile,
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
  disabled: boolean;
  onSaveProfile: (profile: BackupProfile) => Promise<void>;
  onDeleteProfile: (id: string) => Promise<void>;
  onLoadProfile: (resolved: ResolvedProfile, autoScan: boolean) => void;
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
  disabled,
  onSaveProfile,
  onDeleteProfile,
  onLoadProfile,
  onClose,
}: ProfilesModalProps) {
  const [name, setName] = useState("");
  const [autoPrompt, setAutoPrompt] = useState(true);
  const [verifyCopy, setVerifyCopy] = useState(currentVerifyAfterCopy);
  const [scheduleHours, setScheduleHours] = useState<number>(0);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setVerifyCopy(currentVerifyAfterCopy);
    }
  }, [open, currentVerifyAfterCopy]);

  if (!open) return null;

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
      });
      setName("");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[#141414] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Bookmark className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">Saved Backup Profiles</h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {profiles.length}
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4 text-xs">
          {/* Save Current Setup Form */}
          <div className="rounded-lg border border-neutral-800 bg-[#101010] p-3.5">
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
              <Plus className="h-3.5 w-3.5" />
              <span>Save Current Setup as Profile</span>
            </div>

            {currentSource && currentDest ? (
              <>
                <div className="mb-2.5 space-y-0.5 rounded border border-neutral-800/80 bg-[#0A0A0A] px-2.5 py-1.5 font-mono text-[11px] text-neutral-400">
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
                    className="flex-1 rounded-md border border-neutral-800 bg-[#0A0A0A] px-3 py-1.5 text-xs text-neutral-100 placeholder-neutral-600 focus:border-neutral-400 focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={!canSaveCurrent || disabled || saving}
                    onClick={() => void handleCreate()}
                    className="rounded-md bg-neutral-100 px-3.5 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-white disabled:opacity-40"
                  >
                    {saving ? "Saving..." : "Save Profile"}
                  </button>
                </div>

                <div className="mt-2.5 flex flex-wrap items-center gap-4 text-[11px] text-neutral-300">
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={autoPrompt}
                      onChange={(e) => setAutoPrompt(e.target.checked)}
                      className="h-3.5 w-3.5 accent-neutral-200"
                    />
                    <Bell className="h-3 w-3 text-neutral-400" />
                    Auto-prompt when USB drive connects
                  </label>

                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={verifyCopy}
                      onChange={(e) => setVerifyCopy(e.target.checked)}
                      className="h-3.5 w-3.5 accent-neutral-200"
                    />
                    <ShieldCheck className="h-3 w-3 text-emerald-400" />
                    Verify BLAKE3 after copy
                  </label>

                  <label className="inline-flex items-center gap-1.5">
                    <span className="text-neutral-400">Schedule:</span>
                    <select
                      value={scheduleHours}
                      onChange={(e) => setScheduleHours(Number(e.target.value) || 0)}
                      className="cursor-pointer rounded border border-neutral-800 bg-[#0A0A0A] py-0.5 pl-2 pr-7 text-[11px] text-neutral-200 focus:border-neutral-400 focus:outline-none"
                    >
                      <option value={0}>Manual</option>
                      <option value={6}>Every 6h</option>
                      <option value={12}>Every 12h</option>
                      <option value={24}>Every 24h</option>
                    </select>
                  </label>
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
              <div className="rounded-lg border border-dashed border-neutral-800 bg-[#0D0D0D] p-6 text-center text-neutral-500">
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
                          ? "border-neutral-400 bg-[#1B1B1B]"
                          : "border-neutral-800 bg-[#101010]"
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
                            {p.autoPromptOnConnect && p.targetDriveUuid && (
                              <span className="inline-flex items-center gap-0.5 rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-neutral-300">
                                <Bell className="h-2.5 w-2.5 text-sky-400" />
                                Auto-Prompt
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
                            className="inline-flex items-center gap-1 rounded-md bg-neutral-100 px-2.5 py-1.5 text-[11px] font-semibold text-neutral-950 hover:bg-white disabled:opacity-35"
                          >
                            <Play className="h-3 w-3 fill-current" />
                            Load &amp; Scan
                          </button>
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => void onDeleteProfile(p.id)}
                            title="Delete profile"
                            className="rounded-md border border-neutral-800 bg-[#141414] p-1.5 text-neutral-500 hover:border-rose-500/40 hover:text-rose-400 disabled:opacity-40"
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
