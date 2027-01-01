import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  ArchiveRestore,
  Bell,
  Bookmark,
  Database,
  History,
  Loader2,
  RotateCcw,
  ScanSearch,
  Settings,
  ShieldCheck,
  Smartphone,
  X,
  XCircle,
} from "lucide-react";
import { ArchiveModal } from "./components/ArchiveModal";
import { BroSyncLogo } from "./components/BroSyncLogo";
import { CatalogModal } from "./components/CatalogModal";
import { DiffTreeView } from "./components/DiffTreeView";
import { HistoryModal } from "./components/HistoryModal";
import { MirrorConfirmModal } from "./components/MirrorConfirmModal";
import { PathSelectorBar } from "./components/PathSelectorBar";
import { ProfilesModal } from "./components/ProfilesModal";
import { ProgressModal } from "./components/ProgressModal";
import { SettingsModal } from "./components/SettingsModal";
import { SummaryStrip } from "./components/SummaryStrip";
import { SyncFooterBar } from "./components/SyncFooterBar";
import { formatBytes } from "./lib/format";
import { loadPreferences, savePreferences } from "./lib/storage";
import {
  cancelOperation,
  clearHistory,
  deleteProfile,
  executeSync,
  exportHistoryReport,
  getDefaultIgnorePatterns,
  getLogsPath,
  isTauriRuntime,
  listHistory,
  listMountedDrives,
  listProfiles,
  onDrivesChanged,
  onProfileDriveConnected,
  pickExportPath,
  pickFolder,
  saveProfile,
  scanAndDiff,
} from "./lib/tauri";
import {
  buildDiffTree,
  collectAllFolderIds,
  flattenVisibleTree,
  isEntryActionable,
  type TriState,
} from "./lib/tree";
import type {
  BackupProfile,
  CompareMethod,
  DiffEntry,
  DiffStatus,
  DriveInfo,
  HotplugProfileNotification,
  ResolvedProfile,
  ScanProgressEvent,
  ScanResult,
  SyncActionItem,
  SyncHistoryEntry,
  SyncMode,
  SyncProgressEvent,
  SyncReport,
} from "./types/brosync";

const ALL_STATUSES: DiffStatus[] = ["new", "modified", "moved", "identical", "destinationOnly"];

export default function App() {
  const initialPrefs = useMemo(() => loadPreferences(), []);

  const [sourcePath, setSourcePath] = useState("");
  const [destPath, setDestPath] = useState("");
  const [syncMode, setSyncMode] = useState<SyncMode>(initialPrefs.syncMode);
  const [compareMethod, setCompareMethod] = useState<CompareMethod>(initialPrefs.compareMethod);
  const [customIgnorePatterns, setCustomIgnorePatterns] = useState<string[]>(
    initialPrefs.customIgnorePatterns,
  );
  const [defaultIgnorePatterns, setDefaultIgnorePatterns] = useState<string[]>([]);
  const [useTrash, setUseTrash] = useState(initialPrefs.useTrash);
  const [verifyAfterCopy, setVerifyAfterCopy] = useState(initialPrefs.verifyAfterCopy);
  const [detectMoves, setDetectMoves] = useState(initialPrefs.detectMoves);
  const [archiveBeforeOverwrite, setArchiveBeforeOverwrite] = useState(
    initialPrefs.archiveBeforeOverwrite,
  );
  const [archiveMaxVersions, setArchiveMaxVersions] = useState(initialPrefs.archiveMaxVersions);
  const [archiveMaxAgeDays, setArchiveMaxAgeDays] = useState(initialPrefs.archiveMaxAgeDays);
  const [archiveMaxGb, setArchiveMaxGb] = useState(initialPrefs.archiveMaxGb);
  const [throttleMbPerSec, setThrottleMbPerSec] = useState(initialPrefs.throttleMbPerSec);
  const [parallelWorkers, setParallelWorkers] = useState(initialPrefs.parallelWorkers);
  const [encryptPassphrase, setEncryptPassphrase] = useState("");
  const [logsPath, setLogsPath] = useState("~/.local/share/brosync/logs/brosync.log");

  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [loadingDrives, setLoadingDrives] = useState(false);

  // Phase 2 & 3 Modals
  const [profiles, setProfiles] = useState<ResolvedProfile[]>([]);
  const [activeProfile, setActiveProfile] = useState<ResolvedProfile | null>(null);
  const [profilesOpen, setProfilesOpen] = useState(false);
  const [historyEntries, setHistoryEntries] = useState<SyncHistoryEntry[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [catalogOpen, setCatalogOpen] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [hotplugNotice, setHotplugNotice] = useState<HotplugProfileNotification | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [isScanning, setIsScanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgressEvent | null>(null);
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  const [activeStatuses, setActiveStatuses] = useState<Set<DiffStatus>>(
    () => new Set<DiffStatus>(["new", "modified", "moved", "destinationOnly"]),
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(() => new Set());
  const [expandedFolders, setExpandedFolders] = useState<Set<string>>(() => new Set());

  const [mirrorModalOpen, setMirrorModalOpen] = useState(false);
  const [isSyncing, setIsSyncing] = useState(false);
  const [progressModalOpen, setProgressModalOpen] = useState(false);
  const [syncProgress, setSyncProgress] = useState<SyncProgressEvent | null>(null);
  const [syncReport, setSyncReport] = useState<SyncReport | null>(null);

  useEffect(() => {
    savePreferences({
      syncMode,
      compareMethod,
      customIgnorePatterns,
      useTrash,
      verifyAfterCopy,
      detectMoves,
      archiveBeforeOverwrite,
      archiveMaxVersions,
      archiveMaxAgeDays,
      archiveMaxGb,
      throttleMbPerSec,
      parallelWorkers,
    });
  }, [
    syncMode,
    compareMethod,
    customIgnorePatterns,
    useTrash,
    verifyAfterCopy,
    detectMoves,
    archiveBeforeOverwrite,
    archiveMaxVersions,
    archiveMaxAgeDays,
    archiveMaxGb,
    throttleMbPerSec,
    parallelWorkers,
  ]);

  const refreshDrives = useCallback(async () => {
    setLoadingDrives(true);
    try {
      const list = await listMountedDrives();
      setDrives(list);
    } catch {
      // Non-fatal
    } finally {
      setLoadingDrives(false);
    }
  }, []);

  const refreshProfiles = useCallback(async () => {
    try {
      const list = await listProfiles();
      setProfiles(list);
    } catch {
      // Non-fatal
    }
  }, []);

  const refreshHistory = useCallback(async () => {
    try {
      const list = await listHistory();
      setHistoryEntries(list);
    } catch {
      // Non-fatal
    }
  }, []);

  useEffect(() => {
    void refreshDrives();
    void refreshProfiles();
    void refreshHistory();
    void getDefaultIgnorePatterns().then(setDefaultIgnorePatterns);
    void getLogsPath().then(setLogsPath);

    let cancelled = false;
    let unlistenDrives: (() => void) | undefined;
    let unlistenHotplug: (() => void) | undefined;

    void onDrivesChanged((nextDrives) => {
      setDrives(nextDrives);
      void refreshProfiles();
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenDrives = fn;
    });

    void onProfileDriveConnected((notice) => {
      setHotplugNotice(notice);
      void refreshProfiles();
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenHotplug = fn;
    });

    return () => {
      cancelled = true;
      unlistenDrives?.();
      unlistenHotplug?.();
    };
  }, [refreshDrives, refreshProfiles, refreshHistory]);

  const handleSyncModeChange = (nextMode: SyncMode) => {
    setSyncMode(nextMode);
    if (!scanResult) return;
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      for (const entry of scanResult.entries) {
        if (entry.status === "destinationOnly") {
          if (nextMode === "mirror") next.add(entry.relativePath);
          else next.delete(entry.relativePath);
        }
      }
      return next;
    });
  };

  const handleBrowseSource = async () => {
    const picked = await pickFolder("Select Source Folder", sourcePath);
    if (picked) {
      setSourcePath(picked);
      setActiveProfile(null);
      setScanResult(null);
    }
  };

  const handleBrowseDest = async () => {
    const picked = await pickFolder("Select Destination Folder", destPath);
    if (picked) {
      setDestPath(picked);
      setActiveProfile(null);
      setScanResult(null);
    }
  };

  const handleSwapPaths = () => {
    setSourcePath(destPath);
    setDestPath(sourcePath);
    setActiveProfile(null);
    setScanResult(null);
  };

  const handleClearWorkspace = () => {
    setSourcePath("");
    setDestPath("");
    setActiveProfile(null);
    setScanResult(null);
    setScanProgress(null);
    setSelectedPaths(new Set());
    setExpandedFolders(new Set());
    setSearchQuery("");
    setErrorBanner(null);
    setHotplugNotice(null);
    setSyncReport(null);
  };

  const runScanWithParams = useCallback(
    async (params: {
      source: string;
      destination: string;
      mode: SyncMode;
      compare: CompareMethod;
      ignore: string[];
      moves: boolean;
      encrypted: boolean;
    }) => {
      if (!params.source.trim() || !params.destination.trim()) return;
      if (!isTauriRuntime()) {
        setErrorBanner(
          "BroSync requires the Tauri desktop runtime to access local filesystems. Run `npm run tauri dev` on Linux.",
        );
        return;
      }

      setErrorBanner(null);
      setIsScanning(true);
      setScanProgress(null);

      try {
        const result = await scanAndDiff(
          {
            source: params.source.trim(),
            destination: params.destination.trim(),
            mode: params.mode,
            compareMethod: params.compare,
            ignorePatterns: params.ignore,
            detectMoves: params.moves,
            encryptedMode: params.encrypted,
          },
          (evt) => setScanProgress(evt),
        );

        setScanResult(result);

        const initialSelected = new Set<string>();
        for (const entry of result.entries) {
          if (entry.defaultSelected) {
            initialSelected.add(entry.relativePath);
          }
        }
        setSelectedPaths(initialSelected);

        const hasDiffs =
          result.summary.newCount > 0 ||
          result.summary.modifiedCount > 0 ||
          result.summary.movedCount > 0 ||
          result.summary.destOnlyCount > 0;
        setActiveStatuses(
          new Set<DiffStatus>(
            hasDiffs ? ["new", "modified", "moved", "destinationOnly"] : ALL_STATUSES,
          ),
        );

        const tree = buildDiffTree(result.entries, params.mode);
        const topLevelFolders = Array.from(tree.folders.values()).map((f) => f.id);
        setExpandedFolders(new Set(topLevelFolders));
      } catch (err) {
        setErrorBanner(typeof err === "string" ? err : String(err));
      } finally {
        setIsScanning(false);
      }
    },
    [],
  );

  const handleScan = useCallback(() => {
    void runScanWithParams({
      source: sourcePath,
      destination: destPath,
      mode: syncMode,
      compare: compareMethod,
      ignore: customIgnorePatterns,
      moves: detectMoves,
      encrypted: encryptPassphrase.trim().length > 0,
    });
  }, [
    runScanWithParams,
    sourcePath,
    destPath,
    syncMode,
    compareMethod,
    customIgnorePatterns,
    detectMoves,
    encryptPassphrase,
  ]);

  const handleLoadProfile = (resolved: ResolvedProfile, autoScan: boolean) => {
    const p = resolved.profile;
    setActiveProfile(resolved);
    setSourcePath(p.sourcePath);
    setDestPath(resolved.resolvedDestPath);
    setSyncMode(p.syncMode);
    setCompareMethod(p.compareMethod);
    setCustomIgnorePatterns(p.ignorePatterns);
    setUseTrash(p.useTrash);
    setVerifyAfterCopy(p.verifyAfterCopy);
    setArchiveBeforeOverwrite(p.archiveBeforeOverwrite);
    setDetectMoves(p.detectMoves);
    setThrottleMbPerSec(p.maxBytesPerSec ? Math.round(p.maxBytesPerSec / (1024 * 1024)) : 0);
    setScanResult(null);
    setProfilesOpen(false);
    setHotplugNotice(null);

    if (autoScan) {
      void runScanWithParams({
        source: p.sourcePath,
        destination: resolved.resolvedDestPath,
        mode: p.syncMode,
        compare: p.compareMethod,
        ignore: p.ignorePatterns,
        moves: p.detectMoves,
        encrypted: encryptPassphrase.trim().length > 0,
      });
    }
  };

  const handleSaveProfile = async (profile: BackupProfile) => {
    const saved = await saveProfile(profile);
    await refreshProfiles();
    setActiveProfile(saved);
  };

  const handleDeleteProfile = async (id: string) => {
    await deleteProfile(id);
    if (activeProfile?.profile.id === id) {
      setActiveProfile(null);
    }
    await refreshProfiles();
  };

  const handleHotplugOpen = () => {
    if (!hotplugNotice) return;
    const matched = profiles.find((p) => p.profile.id === hotplugNotice.profileId);
    if (matched) {
      handleLoadProfile(matched, true);
    } else {
      setHotplugNotice(null);
      setProfilesOpen(true);
    }
  };

  const handleExportHistory = async (
    entry: SyncHistoryEntry,
    format: "json" | "csv" | "txt",
  ) => {
    const safeName = `brosync-report-${entry.id}.${format}`;
    const targetPath = await pickExportPath(safeName, format);
    if (!targetPath) return;
    await exportHistoryReport(entry.id, format, targetPath);
  };

  const handleClearHistory = async () => {
    await clearHistory();
    await refreshHistory();
  };

  const filteredEntries = useMemo<DiffEntry[]>(() => {
    if (!scanResult) return [];
    const q = searchQuery.trim().toLowerCase();
    return scanResult.entries.filter((e) => {
      if (!activeStatuses.has(e.status)) return false;
      if (q) {
        const matchPath = e.relativePath.toLowerCase().includes(q);
        const matchOld = e.movedFrom?.toLowerCase().includes(q) ?? false;
        if (!matchPath && !matchOld) return false;
      }
      return true;
    });
  }, [scanResult, activeStatuses, searchQuery]);

  const diffTree = useMemo(
    () => buildDiffTree(filteredEntries, syncMode),
    [filteredEntries, syncMode],
  );

  const visibleRows = useMemo(
    () => flattenVisibleTree(diffTree, expandedFolders, selectedPaths, syncMode),
    [diffTree, expandedFolders, selectedPaths, syncMode],
  );

  const selectionStats = useMemo(() => {
    if (!scanResult) {
      return {
        copyCount: 0,
        moveCount: 0,
        deleteCount: 0,
        deleteBytes: 0,
        transferBytes: 0,
        requiredFreeBytes: 0,
        actions: [] as SyncActionItem[],
      };
    }

    let copyCount = 0;
    let moveCount = 0;
    let deleteCount = 0;
    let deleteBytes = 0;
    let transferBytes = 0;
    let netDelta = 0;
    let maxOverwriteSize = 0;
    const actions: SyncActionItem[] = [];

    for (const entry of scanResult.entries) {
      if (!isEntryActionable(entry, syncMode) || !selectedPaths.has(entry.relativePath)) {
        continue;
      }

      if (entry.status === "moved" && entry.movedFrom) {
        moveCount += 1;
        actions.push({
          relativePath: entry.relativePath,
          action: "moveRenamed",
          expectedSrcSize: entry.srcSize,
          expectedSrcMtime: entry.srcMtime,
          moveFromPath: entry.movedFrom,
        });
      } else if (entry.status === "new") {
        const sz = entry.srcSize ?? 0;
        copyCount += 1;
        transferBytes += sz;
        netDelta += sz;
        actions.push({
          relativePath: entry.relativePath,
          action: "copyNew",
          expectedSrcSize: entry.srcSize,
          expectedSrcMtime: entry.srcMtime,
          moveFromPath: null,
        });
      } else if (entry.status === "modified") {
        const srcSz = entry.srcSize ?? 0;
        const dstSz = entry.dstSize ?? 0;
        copyCount += 1;
        transferBytes += srcSz;
        if (archiveBeforeOverwrite) {
          netDelta += srcSz;
        } else {
          netDelta += srcSz - dstSz;
          if (srcSz > maxOverwriteSize) maxOverwriteSize = srcSz;
        }
        actions.push({
          relativePath: entry.relativePath,
          action: "overwriteModified",
          expectedSrcSize: entry.srcSize,
          expectedSrcMtime: entry.srcMtime,
          moveFromPath: null,
        });
      } else if (entry.status === "destinationOnly" && syncMode === "mirror") {
        const dstSz = entry.dstSize ?? 0;
        deleteCount += 1;
        deleteBytes += dstSz;
        if (!useTrash && !archiveBeforeOverwrite) {
          netDelta -= dstSz;
        }
        actions.push({
          relativePath: entry.relativePath,
          action: "deleteDestOnly",
          expectedSrcSize: null,
          expectedSrcMtime: null,
          moveFromPath: null,
        });
      }
    }

    const requiredFreeBytes = Math.max(0, netDelta) + maxOverwriteSize;
    return {
      copyCount,
      moveCount,
      deleteCount,
      deleteBytes,
      transferBytes,
      requiredFreeBytes,
      actions,
    };
  }, [scanResult, selectedPaths, syncMode, useTrash, archiveBeforeOverwrite]);

  const runSyncWithActions = async (actions: SyncActionItem[]) => {
    if (!scanResult || actions.length === 0) return;

    setMirrorModalOpen(false);
    setErrorBanner(null);
    setSyncReport(null);
    setSyncProgress(null);
    setIsSyncing(true);
    setProgressModalOpen(true);

    try {
      const report = await executeSync(
        {
          scanId: scanResult.scanId,
          source: sourcePath.trim(),
          destination: destPath.trim(),
          mode: syncMode,
          useTrash,
          verifyAfterCopy,
          archiveBeforeOverwrite,
          archiveRetention: {
            maxVersionsPerFile: archiveMaxVersions,
            maxAgeDays: archiveMaxAgeDays,
            maxTotalBytes: archiveMaxGb * 1024 * 1024 * 1024,
          },
          maxBytesPerSec: throttleMbPerSec > 0 ? throttleMbPerSec * 1024 * 1024 : null,
          parallelWorkers: parallelWorkers > 0 ? parallelWorkers : null,
          encryptPassphrase: encryptPassphrase.trim() ? encryptPassphrase : null,
          profileId: activeProfile?.profile.id ?? null,
          profileName: activeProfile?.profile.name ?? null,
          compareMethod,
          actions,
        },
        (evt) => setSyncProgress(evt),
      );
      setSyncReport(report);
    } catch (err) {
      setProgressModalOpen(false);
      setErrorBanner(typeof err === "string" ? err : String(err));
    } finally {
      setIsSyncing(false);
      void refreshDrives();
      void refreshProfiles();
      void refreshHistory();
    }
  };

  const handleStartBackupClick = () => {
    if (syncMode === "mirror" && selectionStats.deleteCount > 0) {
      setMirrorModalOpen(true);
    } else {
      void runSyncWithActions(selectionStats.actions);
    }
  };

  const handleRetryFailed = () => {
    if (!syncReport || syncReport.failedItems.length === 0) return;
    const retryActions = syncReport.failedItems.map((fi) => fi.action);
    void runSyncWithActions(retryActions);
  };

  const handleToggleStatus = (status: DiffStatus) => {
    setActiveStatuses((prev) => {
      const next = new Set(prev);
      if (next.has(status)) next.delete(status);
      else next.add(status);
      return next;
    });
  };

  const handleToggleFolder = (folderId: string) => {
    setExpandedFolders((prev) => {
      const next = new Set(prev);
      if (next.has(folderId)) next.delete(folderId);
      else next.add(folderId);
      return next;
    });
  };

  const handleToggleFolderSelection = (actionablePaths: string[], currentState: TriState) => {
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      const shouldSelect = currentState !== "checked";
      for (const p of actionablePaths) {
        if (shouldSelect) next.add(p);
        else next.delete(p);
      }
      return next;
    });
  };

  const handleToggleFileSelection = (relativePath: string) => {
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      if (next.has(relativePath)) next.delete(relativePath);
      else next.add(relativePath);
      return next;
    });
  };

  const handleSelectAllActionable = () => {
    if (!scanResult) return;
    const next = new Set<string>();
    for (const e of scanResult.entries) {
      if (isEntryActionable(e, syncMode)) {
        next.add(e.relativePath);
      }
    }
    setSelectedPaths(next);
  };

  const busy = isScanning || isSyncing;
  const canScan = sourcePath.trim().length > 0 && destPath.trim().length > 0;
  const canClear =
    !busy &&
    (sourcePath.length > 0 ||
      destPath.length > 0 ||
      scanResult !== null ||
      activeProfile !== null ||
      errorBanner !== null);
  const isMtpActive =
    sourcePath.includes("/gvfs/mtp:") || destPath.includes("/gvfs/mtp:");

  const compareFooterMeta =
    compareMethod === "sizeOnly"
      ? {
          label: "Size Only (MTP)",
          dot: "bg-cyan-500/75",
        }
      : compareMethod === "contentHash"
        ? {
            label: "BLAKE3",
            dot: "bg-violet-500/75",
          }
        : {
            label: "Fast",
            dot: "bg-sky-500/75",
          };

  const scanPhaseLabel =
    scanProgress?.phase === "scanningSource"
      ? "Source"
      : scanProgress?.phase === "scanningDestination"
        ? "Dest"
        : scanProgress?.phase === "hashing"
          ? "BLAKE3"
          : scanProgress?.phase === "detectingMoves"
            ? "Moves"
            : "Scanning";

  const statusBarState = isSyncing
    ? {
        dot: "bg-amber-500/80 animate-pulse",
        text:
          syncProgress?.stage === "moving"
            ? "Renaming moved files..."
            : syncProgress?.stage === "archiving"
              ? "Archiving previous version..."
              : syncProgress?.stage === "flushing"
                ? "Flushing OS buffers to drive..."
                : syncProgress?.stage === "verifying"
                  ? "Verifying BLAKE3 checksum..."
                  : syncProgress?.stage === "deleting"
                    ? `Removing orphans (${syncProgress.completedFiles}/${syncProgress.totalFiles})`
                    : `Syncing (${syncProgress?.completedFiles ?? 0}/${syncProgress?.totalFiles ?? 0})`,
      }
    : isScanning
      ? {
          dot: "bg-sky-500/80 animate-pulse",
          text: `Scanning ${scanPhaseLabel} (${scanProgress?.filesScanned.toLocaleString() ?? 0} files)`,
        }
      : errorBanner
        ? { dot: "bg-rose-500/80", text: "Attention required" }
        : scanResult
          ? {
              dot: "bg-emerald-500/80",
              text: `Diff ready · ${scanResult.entries.length.toLocaleString()} files scanned`,
            }
          : { dot: "bg-neutral-500", text: "Ready" };

  return (
    <div className="flex h-screen flex-col bg-[#0D0D0D] text-neutral-100">
      {/* Header: Logo Top-Left · Safe Copy / Mirror Center · Scan, Catalog, Archive, Profiles, History, Settings Right */}
      <header className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-neutral-800/90 bg-[#141414] px-4 py-2.5">
        {/* Left: Logo + Brand Name + Active Profile Pill */}
        <div className="flex min-w-0 items-center gap-2.5">
          <BroSyncLogo className="h-7 w-7 shrink-0" />
          <h1 className="text-[15px] font-bold tracking-tight text-white">BroSync</h1>
          {activeProfile && (
            <span className="inline-flex max-w-[170px] items-center gap-1 rounded-md border border-neutral-800 bg-[#1A1A1A] px-2 py-0.5 text-[11px] text-neutral-300">
              <Bookmark className="h-3 w-3 shrink-0 text-emerald-400" />
              <span className="truncate">{activeProfile.profile.name}</span>
              <button
                type="button"
                onClick={() => setActiveProfile(null)}
                title="Detach active profile"
                className="ml-0.5 text-neutral-500 hover:text-white"
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          )}
        </div>

        {/* Center: Mode Toggle (Matte Safe Copy / Mirror) + Compare Method Dropdown */}
        <div className="flex items-center justify-center gap-2">
          <div className="inline-flex h-8 items-center rounded-md border border-neutral-800 bg-[#0B0B0B] p-0.5 text-xs">
            <button
              type="button"
              disabled={busy}
              onClick={() => handleSyncModeChange("safeCopy")}
              className={`inline-flex h-full items-center gap-1.5 rounded px-2.5 font-medium transition-colors ${
                syncMode === "safeCopy"
                  ? "border border-emerald-700/45 bg-emerald-950/85 text-emerald-200/95"
                  : "border border-transparent text-neutral-400 hover:text-neutral-200"
              }`}
            >
              <ShieldCheck
                className={`h-3.5 w-3.5 ${
                  syncMode === "safeCopy" ? "text-emerald-400/90" : "text-emerald-600/65"
                }`}
              />
              Safe Copy
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => handleSyncModeChange("mirror")}
              className={`inline-flex h-full items-center gap-1.5 rounded px-2.5 font-medium transition-colors ${
                syncMode === "mirror"
                  ? "border border-rose-700/45 bg-rose-950/85 text-rose-200/95"
                  : "border border-transparent text-neutral-400 hover:text-neutral-200"
              }`}
            >
              <AlertTriangle
                className={`h-3.5 w-3.5 ${
                  syncMode === "mirror" ? "text-rose-400/90" : "text-rose-600/65"
                }`}
              />
              Mirror
            </button>
          </div>

          <select
            aria-label="Compare method"
            title="Comparison method"
            disabled={busy}
            value={compareMethod}
            onChange={(e) => setCompareMethod(e.target.value as CompareMethod)}
            className="h-8 cursor-pointer rounded-md border border-neutral-800 bg-[#0B0B0B] pl-2.5 pr-7 text-xs font-medium text-neutral-300 transition-colors hover:border-neutral-700 hover:text-neutral-100 focus:border-neutral-500 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50"
          >
            <option value="fastMetadata">Fast (Metadata)</option>
            <option value="sizeOnly">Size Only (MTP)</option>
            <option value="contentHash">Deep (BLAKE3)</option>
          </select>
        </div>

        {/* Right: Clear + Scan + Catalog + Archive + Profiles + History + Settings */}
        <div className="flex items-center justify-end gap-1.5">
          {isScanning && scanProgress && (
            <div className="mr-1 flex max-w-[140px] items-center gap-1.5 text-xs text-neutral-300">
              <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-neutral-200" />
              <span className="truncate">
                {scanPhaseLabel}: <strong>{scanProgress.filesScanned.toLocaleString()}</strong>
              </span>
            </div>
          )}

          {isScanning ? (
            <button
              type="button"
              onClick={() => void cancelOperation()}
              className="inline-flex items-center gap-1.5 rounded-md border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-500/25"
            >
              <XCircle className="h-3.5 w-3.5" />
              Cancel
            </button>
          ) : (
            <>
              {canClear && (
                <button
                  type="button"
                  onClick={handleClearWorkspace}
                  title="Clear paths and diff results to reset workspace"
                  className="inline-flex h-8 items-center gap-1.5 rounded-md border border-neutral-800 bg-[#1A1A1A] px-2.5 text-xs font-medium text-neutral-300 transition-colors hover:border-rose-500/40 hover:bg-rose-500/10 hover:text-rose-200"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Clear
                </button>
              )}
              <button
                type="button"
                disabled={!canScan || busy}
                onClick={handleScan}
                className="inline-flex h-8 items-center gap-1.5 rounded-md bg-neutral-100 px-3 text-xs font-semibold text-neutral-950 shadow-sm hover:bg-white disabled:cursor-not-allowed disabled:opacity-35"
              >
                <ScanSearch className="h-3.5 w-3.5" />
                Scan &amp; Compare
              </button>
            </>
          )}

          <button
            type="button"
            disabled={busy}
            onClick={() => setCatalogOpen(true)}
            title="Offline Drive Catalog & Cross-Drive Duplicate Finder"
            aria-label="Open Drive Catalog"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[#1A1A1A] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-white disabled:opacity-50"
          >
            <Database className="h-4 w-4" />
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => setArchiveOpen(true)}
            title="Version Archive (BroSync Archive) & Restore"
            aria-label="Open Archive Versions"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[#1A1A1A] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-white disabled:opacity-50"
          >
            <ArchiveRestore className="h-4 w-4" />
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => {
              void refreshProfiles();
              setProfilesOpen(true);
            }}
            title="Saved Backup Profiles"
            aria-label="Open Saved Profiles"
            className="relative flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[#1A1A1A] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-white disabled:opacity-50"
          >
            <Bookmark className="h-4 w-4" />
            {profiles.length > 0 && (
              <span className="absolute -right-1 -top-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-neutral-200 px-1 text-[9px] font-bold text-neutral-950">
                {profiles.length}
              </span>
            )}
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => {
              void refreshHistory();
              setHistoryOpen(true);
            }}
            title="Backup History & Exportable Reports"
            aria-label="Open Backup History"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[#1A1A1A] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-white disabled:opacity-50"
          >
            <History className="h-4 w-4" />
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => setSettingsOpen(true)}
            title="Settings"
            aria-label="Open Settings"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[#1A1A1A] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-white disabled:opacity-50"
          >
            <Settings className="h-4 w-4" />
          </button>
        </div>
      </header>

      {/* Hotplug Profile Auto-Detected Banner */}
      {hotplugNotice && (
        <div className="flex items-center justify-between gap-3 border-b border-emerald-500/30 bg-emerald-500/10 px-4 py-2 text-xs text-emerald-100">
          <div className="flex items-center gap-2">
            <Bell className="h-4 w-4 shrink-0 text-emerald-400" />
            <span>
              Drive <strong>{hotplugNotice.driveName}</strong> connected — profile{" "}
              <strong>{hotplugNotice.profileName}</strong>
              {hotplugNotice.pendingFiles > 0
                ? ` has ${hotplugNotice.pendingFiles.toLocaleString()} files (${formatBytes(hotplugNotice.pendingBytes)}) ready to back up.`
                : " is online and ready to review."}
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onClick={handleHotplugOpen}
              className="rounded-md border border-emerald-700/50 bg-emerald-950/90 px-3 py-1 text-[11px] font-semibold text-emerald-200 hover:bg-emerald-900/90"
            >
              Load &amp; Scan
            </button>
            <button
              type="button"
              onClick={() => setHotplugNotice(null)}
              className="text-emerald-300 hover:text-white"
            >
              Dismiss
            </button>
          </div>
        </div>
      )}

      {/* Contextual Banners */}
      {syncMode === "mirror" && (
        <div className="flex items-center gap-2 border-b border-rose-500/25 bg-rose-500/10 px-4 py-1.5 text-xs text-rose-200">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-rose-400" />
          <span>
            <strong>Mirror Mode active:</strong> Selected{" "}
            <span className="font-semibold text-rose-300">Destination-Only</span> files will be{" "}
            {archiveBeforeOverwrite
              ? "archived to BroSync Archive"
              : useTrash
                ? "moved to Linux Trash"
                : "permanently deleted"}
            .
          </span>
        </div>
      )}

      {isMtpActive && (
        <div className="flex items-center gap-2 border-b border-sky-500/25 bg-sky-500/10 px-4 py-1.5 text-xs text-sky-200">
          <Smartphone className="h-3.5 w-3.5 shrink-0 text-sky-400" />
          <span>
            <strong>Android MTP detected:</strong> Keep your phone unlocked on USB{" "}
            <em>File Transfer</em>. Tip: choose <strong>Size Only (MTP)</strong> in Settings for
            fast media backups.
          </span>
        </div>
      )}

      {errorBanner && (
        <div className="flex items-center gap-2 border-b border-rose-500/30 bg-rose-500/10 px-4 py-2 text-xs text-rose-200">
          <AlertCircle className="h-4 w-4 shrink-0 text-rose-400" />
          <span className="flex-1">{errorBanner}</span>
          <button
            type="button"
            onClick={() => setErrorBanner(null)}
            className="text-rose-300 hover:text-white"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Top/Main Workspace: Diff Tree or Minimal Empty State */}
      {scanResult ? (
        <div className="flex min-h-0 flex-1 flex-col">
          <SummaryStrip
            summary={scanResult.summary}
            warnings={scanResult.warnings}
            activeStatuses={activeStatuses}
            searchQuery={searchQuery}
            onToggleStatus={handleToggleStatus}
            onSearchChange={setSearchQuery}
            onSelectAllActionable={handleSelectAllActionable}
            onDeselectAll={() => setSelectedPaths(new Set())}
            onExpandAll={() => setExpandedFolders(new Set(collectAllFolderIds(diffTree)))}
            onCollapseAll={() => setExpandedFolders(new Set())}
          />
          <DiffTreeView
            rows={visibleRows}
            syncMode={syncMode}
            onToggleFolder={handleToggleFolder}
            onToggleFolderSelection={handleToggleFolderSelection}
            onToggleFileSelection={handleToggleFileSelection}
          />
        </div>
      ) : (
        <main className="flex flex-1 flex-col items-center justify-center bg-[#0D0D0D] p-8 text-center">
          <BroSyncLogo className="h-14 w-14 opacity-90" />
          <h2 className="mt-4 text-sm font-semibold text-neutral-200">
            Select Source &amp; Destination Below
          </h2>
          <p className="mt-1.5 max-w-md text-xs leading-relaxed text-neutral-500">
            Pick folders, load a saved{" "}
            <button
              type="button"
              onClick={() => setProfilesOpen(true)}
              className="font-medium text-neutral-300 underline decoration-neutral-700 hover:text-white"
            >
              Profile
            </button>
            , or search unplugged drives in{" "}
            <button
              type="button"
              onClick={() => setCatalogOpen(true)}
              className="font-medium text-neutral-300 underline decoration-neutral-700 hover:text-white"
            >
              Drive Catalog
            </button>
            .
          </p>
        </main>
      )}

      {/* Bottom Splitview Panel */}
      <PathSelectorBar
        sourcePath={sourcePath}
        destPath={destPath}
        drives={drives}
        loadingDrives={loadingDrives}
        disabled={busy}
        onSourceChange={(p) => {
          setSourcePath(p);
          setActiveProfile(null);
          setScanResult(null);
        }}
        onDestChange={(p) => {
          setDestPath(p);
          setActiveProfile(null);
          setScanResult(null);
        }}
        onBrowseSource={() => void handleBrowseSource()}
        onBrowseDest={() => void handleBrowseDest()}
        onSwapPaths={handleSwapPaths}
        onRefreshDrives={() => void refreshDrives()}
      />

      {/* Action Footer Bar */}
      {scanResult && (
        <SyncFooterBar
          selectedCopyCount={selectionStats.copyCount}
          selectedMoveCount={selectionStats.moveCount}
          selectedDeleteCount={selectionStats.deleteCount}
          selectedTransferBytes={selectionStats.transferBytes}
          requiredFreeBytes={selectionStats.requiredFreeBytes}
          destFreeBytes={scanResult.destFreeBytes}
          destTotalBytes={scanResult.destTotalBytes}
          destFsType={scanResult.destFsType}
          syncMode={syncMode}
          disabled={busy}
          onStartBackup={handleStartBackupClick}
        />
      )}

      {/* Always-Visible Slim Matte Footer Status Bar */}
      <div className="flex select-none items-center justify-between gap-3 border-t border-neutral-800/80 bg-[#090909] px-4 py-1.5 text-[11px] text-neutral-400">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {/* Operational Status Pill */}
          <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
            <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusBarState.dot}`} />
            <span className="truncate font-medium">{statusBarState.text}</span>
          </span>

          {/* Sync Mode Indicator (Matte) */}
          <span
            className={`inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 font-medium ${
              syncMode === "mirror" ? "text-rose-300/85" : "text-emerald-300/85"
            }`}
          >
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                syncMode === "mirror" ? "bg-rose-500/80" : "bg-emerald-500/80"
              }`}
            />
            {syncMode === "mirror" ? "Mirror" : "Safe Copy"}
          </span>

          {/* Compare Method Indicator (Matte) */}
          <button
            type="button"
            disabled={busy}
            onClick={() => setSettingsOpen(true)}
            title="Click to configure comparison method and backup options"
            className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 font-medium text-neutral-300 transition-colors hover:border-neutral-700 hover:text-neutral-100 disabled:opacity-60"
          >
            <span className={`h-1.5 w-1.5 rounded-full ${compareFooterMeta.dot}`} />
            Compare: {compareFooterMeta.label}
          </button>

          {detectMoves && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-cyan-500/75" />
              Move Detect
            </span>
          )}
          {archiveBeforeOverwrite && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-teal-500/75" />
              Archive
            </span>
          )}
          {verifyAfterCopy && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-500/75" />
              BLAKE3 Verify
            </span>
          )}
          {throttleMbPerSec > 0 && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-amber-500/75" />
              {throttleMbPerSec} MB/s cap
            </span>
          )}
          {encryptPassphrase.trim().length > 0 && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-violet-500/75" />
              Vault Encrypted
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-400">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                drives.length > 0 ? "bg-emerald-500/80" : "bg-neutral-600"
              }`}
            />
            <span className={drives.length > 0 ? "text-neutral-200" : ""}>
              {drives.length === 1 ? "1 device" : `${drives.length} devices`}
            </span>
          </span>
          {scanResult && scanResult.destTotalBytes > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full border border-neutral-800/90 bg-[#121212] px-2.5 py-0.5 text-neutral-300">
              <span className="uppercase text-neutral-500">{scanResult.destFsType}</span>
              <span>{formatBytes(scanResult.destFreeBytes)} free</span>
            </span>
          )}
          <span className="font-mono text-[10px] text-neutral-500">v1.0.0</span>
        </div>
      </div>

      {/* Modals */}
      <CatalogModal
        open={catalogOpen}
        liveDrives={drives}
        onClose={() => setCatalogOpen(false)}
      />

      <ArchiveModal
        open={archiveOpen}
        sourcePath={sourcePath}
        destPath={destPath}
        onClose={() => setArchiveOpen(false)}
      />

      <ProfilesModal
        open={profilesOpen}
        profiles={profiles}
        activeProfileId={activeProfile?.profile.id ?? null}
        currentSource={sourcePath}
        currentDest={destPath}
        currentMode={syncMode}
        currentCompare={compareMethod}
        currentIgnorePatterns={customIgnorePatterns}
        currentUseTrash={useTrash}
        currentVerifyAfterCopy={verifyAfterCopy}
        currentArchiveBeforeOverwrite={archiveBeforeOverwrite}
        currentDetectMoves={detectMoves}
        currentThrottleMbPerSec={throttleMbPerSec}
        disabled={busy}
        onSaveProfile={handleSaveProfile}
        onDeleteProfile={handleDeleteProfile}
        onLoadProfile={handleLoadProfile}
        onClose={() => setProfilesOpen(false)}
      />

      <HistoryModal
        open={historyOpen}
        entries={historyEntries}
        onExport={handleExportHistory}
        onClearHistory={handleClearHistory}
        onClose={() => setHistoryOpen(false)}
      />

      <SettingsModal
        open={settingsOpen}
        syncMode={syncMode}
        compareMethod={compareMethod}
        useTrash={useTrash}
        verifyAfterCopy={verifyAfterCopy}
        detectMoves={detectMoves}
        archiveBeforeOverwrite={archiveBeforeOverwrite}
        archiveMaxVersions={archiveMaxVersions}
        archiveMaxAgeDays={archiveMaxAgeDays}
        archiveMaxGb={archiveMaxGb}
        throttleMbPerSec={throttleMbPerSec}
        parallelWorkers={parallelWorkers}
        encryptPassphrase={encryptPassphrase}
        logsPath={logsPath}
        defaultIgnorePatterns={defaultIgnorePatterns}
        customIgnorePatterns={customIgnorePatterns}
        disabled={busy}
        onSyncModeChange={handleSyncModeChange}
        onCompareMethodChange={setCompareMethod}
        onUseTrashChange={setUseTrash}
        onVerifyAfterCopyChange={setVerifyAfterCopy}
        onDetectMovesChange={setDetectMoves}
        onArchiveBeforeOverwriteChange={setArchiveBeforeOverwrite}
        onArchiveRetentionChange={(v, d, g) => {
          setArchiveMaxVersions(v);
          setArchiveMaxAgeDays(d);
          setArchiveMaxGb(g);
        }}
        onThrottleChange={setThrottleMbPerSec}
        onParallelWorkersChange={setParallelWorkers}
        onEncryptPassphraseChange={setEncryptPassphrase}
        onCustomIgnoreChange={setCustomIgnorePatterns}
        onClose={() => setSettingsOpen(false)}
      />

      <MirrorConfirmModal
        open={mirrorModalOpen}
        deleteCount={selectionStats.deleteCount}
        deleteBytes={selectionStats.deleteBytes}
        copyCount={selectionStats.copyCount}
        useTrash={useTrash}
        archiveBeforeOverwrite={archiveBeforeOverwrite}
        onUseTrashChange={setUseTrash}
        onConfirm={() => void runSyncWithActions(selectionStats.actions)}
        onCancel={() => setMirrorModalOpen(false)}
      />

      <ProgressModal
        open={progressModalOpen}
        isSyncing={isSyncing}
        progress={syncProgress}
        report={syncReport}
        onCancelSync={() => void cancelOperation()}
        onRetryFailed={handleRetryFailed}
        onRescan={() => {
          setProgressModalOpen(false);
          handleScan();
        }}
        onClose={() => setProgressModalOpen(false)}
      />
    </div>
  );
}
