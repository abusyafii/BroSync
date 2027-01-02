import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  ArchiveRestore,
  Bell,
  Bookmark,
  CheckCircle2,
  Database,
  History,
  Loader2,
  Moon,
  RotateCcw,
  ScanSearch,
  Settings,
  ShieldCheck,
  Smartphone,
  Sun,
  X,
  XCircle,
} from "lucide-react";
import { ArchiveModal } from "./components/ArchiveModal";
import { BroSyncLogo } from "./components/BroSyncLogo";
import { CatalogModal } from "./components/CatalogModal";
import { DiffTreeView } from "./components/DiffTreeView";
import { FilePreviewModal } from "./components/FilePreviewModal";
import { HistoryModal } from "./components/HistoryModal";
import { MirrorConfirmModal } from "./components/MirrorConfirmModal";
import { PathSelectorBar } from "./components/PathSelectorBar";
import { ProfilesModal } from "./components/ProfilesModal";
import { ProgressModal } from "./components/ProgressModal";
import { SettingsModal } from "./components/SettingsModal";
import { SummaryStrip } from "./components/SummaryStrip";
import { SyncFooterBar } from "./components/SyncFooterBar";
import { formatBytes } from "./lib/format";
import { loadPreferences, savePreferences, type ThemeMode } from "./lib/storage";
import {
  cancelOperation,
  clearHistory,
  deleteProfile,
  executeSync,
  exportHistoryReport,
  getDefaultIgnorePatterns,
  getLogsPath,
  getProfilePassphrase,
  isTauriRuntime,
  listHistory,
  listMountedDrives,
  listProfiles,
  onAutoSyncFinished,
  onDrivesChanged,
  onNativeFileDrop,
  onProfileDriveConnected,
  onTrayOpenProfile,
  pauseOperation,
  pickExportPath,
  pickFolder,
  previewDiffFile,
  resumeOperation,
  revealInFileManager,
  safeEjectDrive,
  saveProfile,
  scanAndDiff,
  setAppRuntimePrefs,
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
  FilePreviewResult,
  HotplugProfileNotification,
  ResolvedProfile,
  ScanProgressEvent,
  ScanResult,
  SymlinkPolicy,
  SyncActionItem,
  SyncActionKind,
  SyncHistoryEntry,
  SyncMode,
  SyncProgressEvent,
  SyncReport,
  TreeSortDir,
  TreeSortField,
} from "./types/brosync";

const ALL_STATUSES: DiffStatus[] = ["new", "modified", "moved", "identical", "destinationOnly"];

export default function App() {
  const initialPrefs = useMemo(() => loadPreferences(), []);

  const [theme, setTheme] = useState<ThemeMode>(initialPrefs.theme);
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
  const [closeToTray, setCloseToTray] = useState(initialPrefs.closeToTray);
  const [preventSleep, setPreventSleep] = useState(initialPrefs.preventSleep);
  const [respectIgnoreFiles, setRespectIgnoreFiles] = useState(initialPrefs.respectIgnoreFiles);
  const [syncEmptyDirs, setSyncEmptyDirs] = useState(initialPrefs.syncEmptyDirs);
  const [symlinkPolicy, setSymlinkPolicy] = useState<SymlinkPolicy>(initialPrefs.symlinkPolicy);
  const [encryptPassphrase, setEncryptPassphrase] = useState("");
  const [logsPath, setLogsPath] = useState("~/.local/share/brosync/logs/brosync.log");

  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [loadingDrives, setLoadingDrives] = useState(false);

  // Modals & Notices
  const [profiles, setProfiles] = useState<ResolvedProfile[]>([]);
  const [activeProfile, setActiveProfile] = useState<ResolvedProfile | null>(null);
  const [profilesOpen, setProfilesOpen] = useState(false);
  const [historyEntries, setHistoryEntries] = useState<SyncHistoryEntry[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [catalogOpen, setCatalogOpen] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [hotplugNotice, setHotplugNotice] = useState<HotplugProfileNotification | null>(null);
  const [infoBanner, setInfoBanner] = useState<string | null>(null);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [isScanning, setIsScanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgressEvent | null>(null);
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  // Diff Tree Filters & Sorting
  const [activeStatuses, setActiveStatuses] = useState<Set<DiffStatus>>(
    () => new Set<DiffStatus>(["new", "modified", "moved", "destinationOnly"]),
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [minSizeBytes, setMinSizeBytes] = useState(0);
  const [sortField, setSortField] = useState<TreeSortField>("name");
  const [sortDir, setSortDir] = useState<TreeSortDir>("asc");
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(() => new Set());
  const [expandedFolders, setExpandedFolders] = useState<Set<string>>(() => new Set());
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  // Quick Diff Preview Modal
  const [previewOpen, setPreviewOpen] = useState(false);
  const [previewPath, setPreviewPath] = useState("");
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewData, setPreviewData] = useState<FilePreviewResult | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);

  // Sync, Pause & Batch Queue State
  const [mirrorModalOpen, setMirrorModalOpen] = useState(false);
  const [isSyncing, setIsSyncing] = useState(false);
  const [isPaused, setIsPaused] = useState(false);
  const [batchStatus, setBatchStatus] = useState<{
    current: number;
    total: number;
    profileName: string;
  } | null>(null);
  const [progressModalOpen, setProgressModalOpen] = useState(false);
  const [syncProgress, setSyncProgress] = useState<SyncProgressEvent | null>(null);
  const [syncReport, setSyncReport] = useState<SyncReport | null>(null);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    savePreferences({
      theme,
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
      closeToTray,
      preventSleep,
      respectIgnoreFiles,
      syncEmptyDirs,
      symlinkPolicy,
    });
    void setAppRuntimePrefs(closeToTray, preventSleep);
  }, [
    theme,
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
    closeToTray,
    preventSleep,
    respectIgnoreFiles,
    syncEmptyDirs,
    symlinkPolicy,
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
    let unlistenAutoSync: (() => void) | undefined;
    let unlistenDrop: (() => void) | undefined;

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

    void onAutoSyncFinished(() => {
      void refreshProfiles();
      void refreshHistory();
      setInfoBanner("Scheduled background Safe Copy backup completed.");
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenAutoSync = fn;
    });

    void onNativeFileDrop((paths, pos) => {
      const first = paths[0];
      if (!first) return;
      const midX = window.innerWidth / 2;
      if (pos.x <= midX) {
        setSourcePath(first);
      } else {
        setDestPath(first);
      }
      setActiveProfile(null);
      setScanResult(null);
      setInfoBanner(
        `Dropped folder assigned to ${pos.x <= midX ? "Source" : "Destination"}: ${first}`,
      );
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenDrop = fn;
    });

    return () => {
      cancelled = true;
      unlistenDrives?.();
      unlistenHotplug?.();
      unlistenAutoSync?.();
      unlistenDrop?.();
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
    setMinSizeBytes(0);
    setErrorBanner(null);
    setInfoBanner(null);
    setHotplugNotice(null);
    setSyncReport(null);
  };

  const handleEjectDrive = async (mountPoint: string, name: string) => {
    setErrorBanner(null);
    try {
      const res = await safeEjectDrive(mountPoint);
      setInfoBanner(`${name}: ${res.message}`);
      await refreshDrives();
      await refreshProfiles();
    } catch (err) {
      setErrorBanner(`Failed to eject '${name}': ${typeof err === "string" ? err : String(err)}`);
    }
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
      respectIgnore: boolean;
      emptyDirs: boolean;
      symlinks: SymlinkPolicy;
    }) => {
      if (!params.source.trim() || !params.destination.trim()) return;
      if (!isTauriRuntime()) {
        setErrorBanner(
          "BroSync requires the Tauri desktop runtime to access local filesystems. Run `npm run tauri dev` on Linux.",
        );
        return;
      }

      setErrorBanner(null);
      setInfoBanner(null);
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
            respectIgnoreFiles: params.respectIgnore,
            syncEmptyDirs: params.emptyDirs,
            symlinkPolicy: params.symlinks,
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
      respectIgnore: respectIgnoreFiles,
      emptyDirs: syncEmptyDirs,
      symlinks: symlinkPolicy,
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
    respectIgnoreFiles,
    syncEmptyDirs,
    symlinkPolicy,
  ]);

  const handleLoadProfile = async (resolved: ResolvedProfile, autoScan: boolean) => {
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
    setRespectIgnoreFiles(p.respectIgnoreFiles);
    setSyncEmptyDirs(p.syncEmptyDirs);
    setSymlinkPolicy(p.symlinkPolicy);
    setScanResult(null);
    setProfilesOpen(false);
    setHotplugNotice(null);

    let effectivePass = encryptPassphrase;
    if (p.useKeyring) {
      const stored = await getProfilePassphrase(p.id);
      if (stored) {
        effectivePass = stored;
        setEncryptPassphrase(stored);
      }
    }

    if (autoScan) {
      void runScanWithParams({
        source: p.sourcePath,
        destination: resolved.resolvedDestPath,
        mode: p.syncMode,
        compare: p.compareMethod,
        ignore: p.ignorePatterns,
        moves: p.detectMoves,
        encrypted: effectivePass.trim().length > 0,
        respectIgnore: p.respectIgnoreFiles,
        emptyDirs: p.syncEmptyDirs,
        symlinks: p.symlinkPolicy,
      });
    }
  };

  const loadProfileRef = useRef(handleLoadProfile);
  loadProfileRef.current = handleLoadProfile;

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void onTrayOpenProfile((profileId) => {
      void listProfiles().then((latest) => {
        setProfiles(latest);
        const match = latest.find((p) => p.profile.id === profileId);
        if (match && match.driveOnline) {
          void loadProfileRef.current(match, true);
        } else {
          setProfilesOpen(true);
        }
      });
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const handleRunBatchOnline = async (onlineProfiles: ResolvedProfile[]) => {
    if (onlineProfiles.length === 0) return;
    setProfilesOpen(false);
    setErrorBanner(null);
    setSyncReport(null);
    setSyncProgress(null);
    setIsPaused(false);
    setIsSyncing(true);
    setProgressModalOpen(true);

    const aggregate: SyncReport = {
      copiedCount: 0,
      updatedCount: 0,
      deletedCount: 0,
      skippedCount: 0,
      movedCount: 0,
      archivedCount: 0,
      encryptedCount: 0,
      resumedCount: 0,
      verifiedCount: 0,
      emptyDirsCreated: 0,
      bytesTransferred: 0,
      durationMs: 0,
      cancelled: false,
      abortedReason: null,
      failedItems: [],
      actionLogs: [],
    };

    try {
      for (let idx = 0; idx < onlineProfiles.length; idx++) {
        const item = onlineProfiles[idx];
        const p = item.profile;
        setBatchStatus({
          current: idx + 1,
          total: onlineProfiles.length,
          profileName: p.name,
        });

        let pass: string | null = encryptPassphrase.trim() ? encryptPassphrase : null;
        if (p.useKeyring) {
          const fromKeyring = await getProfilePassphrase(p.id);
          if (fromKeyring) pass = fromKeyring;
        }

        const scan = await scanAndDiff(
          {
            source: p.sourcePath,
            destination: item.resolvedDestPath,
            mode: p.syncMode,
            compareMethod: p.compareMethod,
            ignorePatterns: p.ignorePatterns,
            detectMoves: p.detectMoves,
            encryptedMode: Boolean(pass),
            respectIgnoreFiles: p.respectIgnoreFiles,
            syncEmptyDirs: p.syncEmptyDirs,
            symlinkPolicy: p.symlinkPolicy,
          },
          () => {},
        );

        const actions: SyncActionItem[] = [];
        for (const e of scan.entries) {
          if (!e.defaultSelected) continue;
          let action: SyncActionKind | null = null;
          if (e.status === "new") action = "copyNew";
          else if (e.status === "modified") action = "overwriteModified";
          else if (e.status === "moved") action = "moveRenamed";
          else if (e.status === "destinationOnly" && p.syncMode === "mirror")
            action = "deleteDestOnly";
          if (!action) continue;
          actions.push({
            relativePath: e.relativePath,
            action,
            expectedSrcSize: e.srcSize,
            expectedSrcMtime: e.srcMtime,
            moveFromPath: e.movedFrom,
          });
        }

        if (actions.length === 0 && scan.emptyDirsToCreate.length === 0) {
          continue;
        }

        const rep = await executeSync(
          {
            scanId: scan.scanId,
            source: p.sourcePath,
            destination: item.resolvedDestPath,
            mode: p.syncMode,
            useTrash: p.useTrash,
            verifyAfterCopy: p.verifyAfterCopy,
            archiveBeforeOverwrite: p.archiveBeforeOverwrite,
            archiveRetention: {
              maxVersionsPerFile: archiveMaxVersions,
              maxAgeDays: archiveMaxAgeDays,
              maxTotalBytes: archiveMaxGb * 1024 * 1024 * 1024,
            },
            maxBytesPerSec: p.maxBytesPerSec,
            parallelWorkers: parallelWorkers > 0 ? parallelWorkers : null,
            encryptPassphrase: pass,
            profileId: p.id,
            profileName: p.name,
            compareMethod: p.compareMethod,
            syncEmptyDirs: p.syncEmptyDirs,
            emptyDirs: scan.emptyDirsToCreate,
            symlinkPolicy: p.symlinkPolicy,
            preSyncHook: p.preSyncHook,
            postSyncHook: p.postSyncHook,
            actions,
          },
          (evt) => setSyncProgress(evt),
        );

        aggregate.copiedCount += rep.copiedCount;
        aggregate.updatedCount += rep.updatedCount;
        aggregate.deletedCount += rep.deletedCount;
        aggregate.skippedCount += rep.skippedCount;
        aggregate.movedCount += rep.movedCount;
        aggregate.archivedCount += rep.archivedCount;
        aggregate.encryptedCount += rep.encryptedCount;
        aggregate.resumedCount += rep.resumedCount;
        aggregate.verifiedCount += rep.verifiedCount;
        aggregate.emptyDirsCreated += rep.emptyDirsCreated;
        aggregate.bytesTransferred += rep.bytesTransferred;
        aggregate.durationMs += rep.durationMs;
        aggregate.failedItems.push(...rep.failedItems);

        if (rep.cancelled) {
          aggregate.cancelled = true;
          break;
        }
        if (rep.abortedReason) {
          aggregate.abortedReason = `[${p.name}] ${rep.abortedReason}`;
          break;
        }
      }
      setSyncReport(aggregate);
    } catch (err) {
      setProgressModalOpen(false);
      setErrorBanner(typeof err === "string" ? err : String(err));
    } finally {
      setIsSyncing(false);
      setIsPaused(false);
      setBatchStatus(null);
      void refreshDrives();
      void refreshProfiles();
      void refreshHistory();
    }
  };

  const handleSaveProfile = async (profile: BackupProfile): Promise<ResolvedProfile> => {
    const saved = await saveProfile(profile);
    await refreshProfiles();
    setActiveProfile(saved);
    return saved;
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
      void handleLoadProfile(matched, true);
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

  const handleSortChange = (field: TreeSortField) => {
    if (sortField === field) {
      setSortDir((d) => (d === "asc" ? "desc" : "asc"));
    } else {
      setSortField(field);
      setSortDir(field === "size" || field === "modified" ? "desc" : "asc");
    }
  };

  const handlePreviewFile = async (relativePath: string) => {
    setPreviewPath(relativePath);
    setPreviewOpen(true);
    setPreviewLoading(true);
    setPreviewData(null);
    setPreviewError(null);
    try {
      const data = await previewDiffFile(sourcePath.trim(), destPath.trim(), relativePath);
      setPreviewData(data);
    } catch (err) {
      setPreviewError(typeof err === "string" ? err : String(err));
    } finally {
      setPreviewLoading(false);
    }
  };

  const handleRevealPath = (side: "source" | "dest", relativePath: string) => {
    const root = (side === "source" ? sourcePath : destPath).trim().replace(/\/+$/, "");
    if (!root) return;
    void revealInFileManager(`${root}/${relativePath}`).catch((err) => {
      setErrorBanner(typeof err === "string" ? err : String(err));
    });
  };

  const handleAddIgnorePattern = (pattern: string) => {
    const nextPatterns = Array.from(new Set([...customIgnorePatterns, pattern]));
    setCustomIgnorePatterns(nextPatterns);
    setInfoBanner(`Added "${pattern}" to ignore rules — re-scanning...`);
    void runScanWithParams({
      source: sourcePath,
      destination: destPath,
      mode: syncMode,
      compare: compareMethod,
      ignore: nextPatterns,
      moves: detectMoves,
      encrypted: encryptPassphrase.trim().length > 0,
      respectIgnore: respectIgnoreFiles,
      emptyDirs: syncEmptyDirs,
      symlinks: symlinkPolicy,
    });
  };

  const filteredEntries = useMemo<DiffEntry[]>(() => {
    if (!scanResult) return [];
    const q = searchQuery.trim().toLowerCase();
    return scanResult.entries.filter((e) => {
      if (!activeStatuses.has(e.status)) return false;
      if (minSizeBytes > 0) {
        const sz = e.srcSize ?? e.dstSize ?? 0;
        if (sz < minSizeBytes) return false;
      }
      if (q) {
        const matchPath = e.relativePath.toLowerCase().includes(q);
        const matchOld = e.movedFrom?.toLowerCase().includes(q) ?? false;
        if (!matchPath && !matchOld) return false;
      }
      return true;
    });
  }, [scanResult, activeStatuses, searchQuery, minSizeBytes]);

  const diffTree = useMemo(
    () => buildDiffTree(filteredEntries, syncMode),
    [filteredEntries, syncMode],
  );

  const visibleRows = useMemo(
    () => flattenVisibleTree(diffTree, expandedFolders, selectedPaths, syncMode, sortField, sortDir),
    [diffTree, expandedFolders, selectedPaths, syncMode, sortField, sortDir],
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

  const ejectableDestDrive = useMemo<DriveInfo | null>(() => {
    const trimmed = destPath.trim();
    if (!trimmed) return null;
    return (
      drives.find((d) => trimmed === d.mountPoint || trimmed.startsWith(`${d.mountPoint}/`)) ??
      null
    );
  }, [drives, destPath]);

  const runSyncWithActions = useCallback(
    async (actions: SyncActionItem[]) => {
      if (!scanResult) return;
      if (actions.length === 0 && scanResult.emptyDirsToCreate.length === 0) return;

      setMirrorModalOpen(false);
      setErrorBanner(null);
      setSyncReport(null);
      setSyncProgress(null);
      setIsPaused(false);
      setBatchStatus(null);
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
            syncEmptyDirs,
            emptyDirs: scanResult.emptyDirsToCreate,
            symlinkPolicy,
            preSyncHook: activeProfile?.profile.preSyncHook ?? null,
            postSyncHook: activeProfile?.profile.postSyncHook ?? null,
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
        setIsPaused(false);
        void refreshDrives();
        void refreshProfiles();
        void refreshHistory();
      }
    },
    [
      scanResult,
      sourcePath,
      destPath,
      syncMode,
      useTrash,
      verifyAfterCopy,
      archiveBeforeOverwrite,
      archiveMaxVersions,
      archiveMaxAgeDays,
      archiveMaxGb,
      throttleMbPerSec,
      parallelWorkers,
      encryptPassphrase,
      activeProfile,
      compareMethod,
      syncEmptyDirs,
      symlinkPolicy,
      refreshDrives,
      refreshProfiles,
      refreshHistory,
    ],
  );

  const handleStartBackupClick = useCallback(() => {
    if (syncMode === "mirror" && selectionStats.deleteCount > 0) {
      setMirrorModalOpen(true);
    } else {
      void runSyncWithActions(selectionStats.actions);
    }
  }, [syncMode, selectionStats.deleteCount, selectionStats.actions, runSyncWithActions]);

  const handleRetryFailed = () => {
    if (!syncReport || syncReport.failedItems.length === 0) return;
    const retryActions = syncReport.failedItems.map((fi) => fi.action);
    void runSyncWithActions(retryActions);
  };

  const handlePauseSync = () => {
    setIsPaused(true);
    void pauseOperation();
  };

  const handleResumeSync = () => {
    setIsPaused(false);
    void resumeOperation();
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

  // Global Keyboard Shortcuts (v1.2.4)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (previewOpen) setPreviewOpen(false);
        else if (settingsOpen) setSettingsOpen(false);
        else if (profilesOpen) setProfilesOpen(false);
        else if (historyOpen) setHistoryOpen(false);
        else if (catalogOpen) setCatalogOpen(false);
        else if (archiveOpen) setArchiveOpen(false);
        else if (mirrorModalOpen) setMirrorModalOpen(false);
        return;
      }
      const mod = e.ctrlKey || e.metaKey;
      if ((mod && e.key.toLowerCase() === "r") || e.key === "F5") {
        if (canScan && !busy) {
          e.preventDefault();
          handleScan();
        }
      } else if (mod && e.key === "Enter") {
        if (scanResult && !busy && selectionStats.actions.length > 0) {
          e.preventDefault();
          handleStartBackupClick();
        }
      } else if (mod && e.key.toLowerCase() === "f") {
        if (scanResult && searchInputRef.current) {
          e.preventDefault();
          searchInputRef.current.focus();
          searchInputRef.current.select();
        }
      } else if (mod && e.key === ",") {
        if (!busy) {
          e.preventDefault();
          setSettingsOpen(true);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    busy,
    canScan,
    scanResult,
    selectionStats.actions.length,
    previewOpen,
    settingsOpen,
    profilesOpen,
    historyOpen,
    catalogOpen,
    archiveOpen,
    mirrorModalOpen,
    handleScan,
    handleStartBackupClick,
  ]);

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
      ? { label: "Size Only (MTP)", dot: "bg-cyan-500/75" }
      : compareMethod === "contentHash"
        ? { label: "BLAKE3", dot: "bg-violet-500/75" }
        : { label: "Fast", dot: "bg-sky-500/75" };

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
        dot: isPaused ? "bg-amber-400" : "bg-amber-500/80 animate-pulse",
        text: isPaused
          ? "Backup paused"
          : syncProgress?.stage === "moving"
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
    <div className="flex h-screen flex-col bg-[var(--bg-canvas)] text-neutral-100">
      {/* Header */}
      <header className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-neutral-800/90 bg-[var(--bg-header)] px-4 py-2.5">
        {/* Left: Logo + Brand Name + Active Profile Pill */}
        <div className="flex min-w-0 items-center gap-2.5">
          <BroSyncLogo className="h-7 w-7 shrink-0" />
          <h1 className="text-[15px] font-bold tracking-tight text-neutral-50">BroSync</h1>
          {activeProfile && (
            <span className="inline-flex max-w-[170px] items-center gap-1 rounded-md border border-neutral-800 bg-[var(--bg-surface)] px-2 py-0.5 text-[11px] text-neutral-300">
              <Bookmark className="h-3 w-3 shrink-0 text-emerald-400" />
              <span className="truncate">{activeProfile.profile.name}</span>
              <button
                type="button"
                onClick={() => setActiveProfile(null)}
                title="Detach active profile"
                className="ml-0.5 text-neutral-500 hover:text-neutral-50"
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          )}
        </div>

        {/* Center: Mode Toggle + Compare Method Dropdown */}
        <div className="flex items-center justify-center gap-2">
          <div className="inline-flex h-8 items-center rounded-md border border-neutral-800 bg-[var(--bg-input)] p-0.5 text-xs">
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
            className="h-8 cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] pl-2.5 pr-7 text-xs font-medium text-neutral-300 transition-colors hover:border-neutral-700 hover:text-neutral-100 focus:border-neutral-500 focus:outline-none disabled:cursor-not-allowed disabled:opacity-50"
          >
            <option value="fastMetadata">Fast (Metadata)</option>
            <option value="sizeOnly">Size Only (MTP)</option>
            <option value="contentHash">Deep (BLAKE3)</option>
          </select>
        </div>

        {/* Right: Clear + Scan + Modals */}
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
                  className="inline-flex h-8 items-center gap-1.5 rounded-md border border-neutral-800 bg-[var(--bg-surface)] px-2.5 text-xs font-medium text-neutral-300 transition-colors hover:border-rose-500/40 hover:bg-rose-500/10 hover:text-rose-200"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  Clear
                </button>
              )}
              <button
                type="button"
                disabled={!canScan || busy}
                onClick={handleScan}
                title="Scan & Compare (Ctrl+R)"
                className="inline-flex h-8 items-center gap-1.5 rounded-md bg-neutral-100 px-3 text-xs font-semibold text-neutral-950 shadow-sm hover:bg-neutral-50 disabled:cursor-not-allowed disabled:opacity-35"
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
            title="Offline Drive Catalog & Bit-Rot Integrity Audit"
            aria-label="Open Drive Catalog"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-50"
          >
            <Database className="h-4 w-4" />
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => setArchiveOpen(true)}
            title="Version Archive (BroSync Archive) & Restore"
            aria-label="Open Archive Versions"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-50"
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
            title="Saved Backup Profiles & Batch Queue"
            aria-label="Open Saved Profiles"
            className="relative flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-50"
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
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-50"
          >
            <History className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={() => setTheme((prev) => (prev === "dark" ? "light" : "dark"))}
            title={theme === "dark" ? "Switch to Light Theme" : "Switch to Dark Theme"}
            aria-label={theme === "dark" ? "Switch to Light Theme" : "Switch to Dark Theme"}
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 transition-colors hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50"
          >
            {theme === "dark" ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={() => setSettingsOpen(true)}
            title="Settings (Ctrl+,)"
            aria-label="Open Settings"
            className="flex h-8 w-8 items-center justify-center rounded-md border border-neutral-800 bg-[var(--bg-surface)] text-neutral-300 hover:border-neutral-700 hover:bg-neutral-800 hover:text-neutral-50 disabled:opacity-50"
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
              className="text-emerald-300 hover:text-neutral-50"
            >
              Dismiss
            </button>
          </div>
        </div>
      )}

      {/* Contextual Info Banner */}
      {infoBanner && (
        <div className="flex items-center gap-2 border-b border-emerald-500/25 bg-emerald-500/10 px-4 py-1.5 text-xs text-emerald-200">
          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
          <span className="flex-1">{infoBanner}</span>
          <button
            type="button"
            onClick={() => setInfoBanner(null)}
            className="text-emerald-300 hover:text-neutral-50"
          >
            Dismiss
          </button>
        </div>
      )}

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
            className="text-rose-300 hover:text-neutral-50"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main Workspace */}
      {scanResult ? (
        <div className="flex min-h-0 flex-1 flex-col">
          <SummaryStrip
            summary={scanResult.summary}
            warnings={scanResult.warnings}
            activeStatuses={activeStatuses}
            searchQuery={searchQuery}
            minSizeBytes={minSizeBytes}
            searchInputRef={searchInputRef}
            onToggleStatus={handleToggleStatus}
            onSearchChange={setSearchQuery}
            onMinSizeChange={setMinSizeBytes}
            onSelectAllActionable={handleSelectAllActionable}
            onDeselectAll={() => setSelectedPaths(new Set())}
            onExpandAll={() => setExpandedFolders(new Set(collectAllFolderIds(diffTree)))}
            onCollapseAll={() => setExpandedFolders(new Set())}
          />
          <DiffTreeView
            rows={visibleRows}
            syncMode={syncMode}
            sortField={sortField}
            sortDir={sortDir}
            onSortChange={handleSortChange}
            onToggleFolder={handleToggleFolder}
            onToggleFolderSelection={handleToggleFolderSelection}
            onToggleFileSelection={handleToggleFileSelection}
            onPreviewFile={(rel) => void handlePreviewFile(rel)}
            onRevealPath={handleRevealPath}
            onAddIgnorePattern={handleAddIgnorePattern}
          />
        </div>
      ) : (
        <main className="flex flex-1 flex-col items-center justify-center bg-[var(--bg-canvas)] p-8 text-center">
          <BroSyncLogo className="h-14 w-14 opacity-90" />
          <h2 className="mt-4 text-sm font-semibold text-neutral-200">
            Select or Drop Source &amp; Destination Folders Below
          </h2>
          <p className="mt-1.5 max-w-md text-xs leading-relaxed text-neutral-500">
            Drop folders onto left/right sides, load a saved{" "}
            <button
              type="button"
              onClick={() => setProfilesOpen(true)}
              className="font-medium text-neutral-300 underline decoration-neutral-700 hover:text-neutral-50"
            >
              Profile
            </button>
            , or audit unplugged drives in{" "}
            <button
              type="button"
              onClick={() => setCatalogOpen(true)}
              className="font-medium text-neutral-300 underline decoration-neutral-700 hover:text-neutral-50"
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
        onEjectDrive={handleEjectDrive}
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
      <div className="flex select-none items-center justify-between gap-3 border-t border-neutral-800/80 bg-[var(--bg-canvas)] px-4 py-1.5 text-[11px] text-neutral-400">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
            <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusBarState.dot}`} />
            <span className="truncate font-medium">{statusBarState.text}</span>
          </span>

          <span
            className={`inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 font-medium ${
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

          <button
            type="button"
            disabled={busy}
            onClick={() => setSettingsOpen(true)}
            title="Click to configure comparison method and backup options"
            className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 font-medium text-neutral-300 transition-colors hover:border-neutral-700 hover:text-neutral-100 disabled:opacity-60"
          >
            <span className={`h-1.5 w-1.5 rounded-full ${compareFooterMeta.dot}`} />
            Compare: {compareFooterMeta.label}
          </button>

          {detectMoves && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-cyan-500/75" />
              Move Detect
            </span>
          )}
          {archiveBeforeOverwrite && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-teal-500/75" />
              Archive
            </span>
          )}
          {verifyAfterCopy && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-500/75" />
              BLAKE3 Verify
            </span>
          )}
          {throttleMbPerSec > 0 && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-amber-500/75" />
              {throttleMbPerSec} MB/s cap
            </span>
          )}
          {encryptPassphrase.trim().length > 0 && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="h-1.5 w-1.5 rounded-full bg-violet-500/75" />
              Vault Encrypted
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span className="inline-flex items-center gap-1.5 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-400">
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
            <span className="inline-flex items-center gap-1 rounded-full border border-neutral-800/90 bg-[var(--bg-header)] px-2.5 py-0.5 text-neutral-300">
              <span className="uppercase text-neutral-500">{scanResult.destFsType}</span>
              <span>{formatBytes(scanResult.destFreeBytes)} free</span>
            </span>
          )}
          <span className="font-mono text-[10px] text-neutral-500">v1.3.0</span>
        </div>
      </div>

      {/* Modals */}
      <FilePreviewModal
        open={previewOpen}
        relativePath={previewPath}
        loading={previewLoading}
        preview={previewData}
        error={previewError}
        onClose={() => setPreviewOpen(false)}
      />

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
        currentRespectIgnoreFiles={respectIgnoreFiles}
        currentSyncEmptyDirs={syncEmptyDirs}
        currentSymlinkPolicy={symlinkPolicy}
        disabled={busy}
        onSaveProfile={handleSaveProfile}
        onDeleteProfile={handleDeleteProfile}
        onLoadProfile={(res, auto) => void handleLoadProfile(res, auto)}
        onRunBatchOnline={(online) => void handleRunBatchOnline(online)}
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
        closeToTray={closeToTray}
        preventSleep={preventSleep}
        respectIgnoreFiles={respectIgnoreFiles}
        syncEmptyDirs={syncEmptyDirs}
        symlinkPolicy={symlinkPolicy}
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
        onCloseToTrayChange={setCloseToTray}
        onPreventSleepChange={setPreventSleep}
        onRespectIgnoreFilesChange={setRespectIgnoreFiles}
        onSyncEmptyDirsChange={setSyncEmptyDirs}
        onSymlinkPolicyChange={setSymlinkPolicy}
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
        isPaused={isPaused}
        batchStatus={batchStatus}
        progress={syncProgress}
        report={syncReport}
        ejectableDrive={ejectableDestDrive}
        onPauseSync={handlePauseSync}
        onResumeSync={handleResumeSync}
        onCancelSync={() => void cancelOperation()}
        onRetryFailed={handleRetryFailed}
        onRescan={() => {
          setProgressModalOpen(false);
          handleScan();
        }}
        onEjectDrive={handleEjectDrive}
        onClose={() => setProgressModalOpen(false)}
      />
    </div>
  );
}
