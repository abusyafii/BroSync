import { useCallback, useEffect, useMemo, useState } from "react";
import {
  AlertCircle,
  AlertTriangle,
  Loader2,
  ScanSearch,
  Settings,
  ShieldCheck,
  Smartphone,
  XCircle,
} from "lucide-react";
import { BroSyncLogo } from "./components/BroSyncLogo";
import { DiffTreeView } from "./components/DiffTreeView";
import { MirrorConfirmModal } from "./components/MirrorConfirmModal";
import { PathSelectorBar } from "./components/PathSelectorBar";
import { ProgressModal } from "./components/ProgressModal";
import { SettingsModal } from "./components/SettingsModal";
import { SummaryStrip } from "./components/SummaryStrip";
import { SyncFooterBar } from "./components/SyncFooterBar";
import { loadPreferences, savePreferences } from "./lib/storage";
import { formatBytes } from "./lib/format";
import {
  cancelOperation,
  executeSync,
  getDefaultIgnorePatterns,
  isTauriRuntime,
  listMountedDrives,
  pickFolder,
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
  CompareMethod,
  DiffEntry,
  DiffStatus,
  DriveInfo,
  ScanProgressEvent,
  ScanResult,
  SyncActionItem,
  SyncMode,
  SyncProgressEvent,
  SyncReport,
} from "./types/brosync";

const ALL_STATUSES: DiffStatus[] = ["new", "modified", "identical", "destinationOnly"];

export default function App() {
  const initialPrefs = useMemo(() => loadPreferences(), []);

  const [sourcePath, setSourcePath] = useState(initialPrefs.sourcePath);
  const [destPath, setDestPath] = useState(initialPrefs.destPath);
  const [syncMode, setSyncMode] = useState<SyncMode>(initialPrefs.syncMode);
  const [compareMethod, setCompareMethod] = useState<CompareMethod>(initialPrefs.compareMethod);
  const [customIgnorePatterns, setCustomIgnorePatterns] = useState<string[]>(
    initialPrefs.customIgnorePatterns,
  );
  const [defaultIgnorePatterns, setDefaultIgnorePatterns] = useState<string[]>([]);
  const [useTrash, setUseTrash] = useState(initialPrefs.useTrash);

  const [drives, setDrives] = useState<DriveInfo[]>([]);
  const [loadingDrives, setLoadingDrives] = useState(false);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [isScanning, setIsScanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgressEvent | null>(null);
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  const [activeStatuses, setActiveStatuses] = useState<Set<DiffStatus>>(
    () => new Set<DiffStatus>(["new", "modified", "destinationOnly"]),
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedPaths, setSelectedPaths] = useState<Set<string>>(() => new Set());
  const [expandedFolders, setExpandedFolders] = useState<Set<string>>(() => new Set());

  const [mirrorModalOpen, setMirrorModalOpen] = useState(false);
  const [isSyncing, setIsSyncing] = useState(false);
  const [progressModalOpen, setProgressModalOpen] = useState(false);
  const [syncProgress, setSyncProgress] = useState<SyncProgressEvent | null>(null);
  const [syncReport, setSyncReport] = useState<SyncReport | null>(null);

  // Persist user preferences in localStorage
  useEffect(() => {
    savePreferences({
      sourcePath,
      destPath,
      syncMode,
      compareMethod,
      customIgnorePatterns,
      useTrash,
    });
  }, [sourcePath, destPath, syncMode, compareMethod, customIgnorePatterns, useTrash]);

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

  useEffect(() => {
    void refreshDrives();
    void getDefaultIgnorePatterns().then(setDefaultIgnorePatterns);
  }, [refreshDrives]);

  const handleSyncModeChange = (nextMode: SyncMode) => {
    setSyncMode(nextMode);
    if (!scanResult) return;
    setSelectedPaths((prev) => {
      const next = new Set(prev);
      for (const entry of scanResult.entries) {
        if (entry.status === "destinationOnly") {
          if (nextMode === "mirror") {
            next.add(entry.relativePath);
          } else {
            next.delete(entry.relativePath);
          }
        }
      }
      return next;
    });
  };

  const handleBrowseSource = async () => {
    const picked = await pickFolder("Select Source Folder", sourcePath);
    if (picked) {
      setSourcePath(picked);
      setScanResult(null);
    }
  };

  const handleBrowseDest = async () => {
    const picked = await pickFolder("Select Destination Folder", destPath);
    if (picked) {
      setDestPath(picked);
      setScanResult(null);
    }
  };

  const handleSwapPaths = () => {
    setSourcePath(destPath);
    setDestPath(sourcePath);
    setScanResult(null);
  };

  const handleScan = useCallback(async () => {
    if (!sourcePath.trim() || !destPath.trim()) return;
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
          source: sourcePath.trim(),
          destination: destPath.trim(),
          mode: syncMode,
          compareMethod,
          ignorePatterns: customIgnorePatterns,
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
        result.summary.destOnlyCount > 0;
      setActiveStatuses(
        new Set<DiffStatus>(
          hasDiffs ? ["new", "modified", "destinationOnly"] : ALL_STATUSES,
        ),
      );

      const tree = buildDiffTree(result.entries, syncMode);
      const topLevelFolders = Array.from(tree.folders.values()).map((f) => f.id);
      setExpandedFolders(new Set(topLevelFolders));
    } catch (err) {
      setErrorBanner(typeof err === "string" ? err : String(err));
    } finally {
      setIsScanning(false);
    }
  }, [sourcePath, destPath, syncMode, compareMethod, customIgnorePatterns]);

  const filteredEntries = useMemo<DiffEntry[]>(() => {
    if (!scanResult) return [];
    const q = searchQuery.trim().toLowerCase();
    return scanResult.entries.filter((e) => {
      if (!activeStatuses.has(e.status)) return false;
      if (q && !e.relativePath.toLowerCase().includes(q)) return false;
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
        deleteCount: 0,
        deleteBytes: 0,
        transferBytes: 0,
        requiredFreeBytes: 0,
        actions: [] as SyncActionItem[],
      };
    }

    let copyCount = 0;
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

      if (entry.status === "new") {
        const sz = entry.srcSize ?? 0;
        copyCount += 1;
        transferBytes += sz;
        netDelta += sz;
        actions.push({
          relativePath: entry.relativePath,
          action: "copyNew",
          expectedSrcSize: entry.srcSize,
          expectedSrcMtime: entry.srcMtime,
        });
      } else if (entry.status === "modified") {
        const srcSz = entry.srcSize ?? 0;
        const dstSz = entry.dstSize ?? 0;
        copyCount += 1;
        transferBytes += srcSz;
        netDelta += srcSz - dstSz;
        if (srcSz > maxOverwriteSize) maxOverwriteSize = srcSz;
        actions.push({
          relativePath: entry.relativePath,
          action: "overwriteModified",
          expectedSrcSize: entry.srcSize,
          expectedSrcMtime: entry.srcMtime,
        });
      } else if (entry.status === "destinationOnly" && syncMode === "mirror") {
        const dstSz = entry.dstSize ?? 0;
        deleteCount += 1;
        deleteBytes += dstSz;
        if (!useTrash) {
          netDelta -= dstSz;
        }
        actions.push({
          relativePath: entry.relativePath,
          action: "deleteDestOnly",
          expectedSrcSize: null,
          expectedSrcMtime: null,
        });
      }
    }

    const requiredFreeBytes = Math.max(0, netDelta) + maxOverwriteSize;
    return {
      copyCount,
      deleteCount,
      deleteBytes,
      transferBytes,
      requiredFreeBytes,
      actions,
    };
  }, [scanResult, selectedPaths, syncMode, useTrash]);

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
      if (isEntryActionable(e, syncMode) && !e.compatibilityIssue) {
        next.add(e.relativePath);
      }
    }
    setSelectedPaths(next);
  };

  const busy = isScanning || isSyncing;
  const canScan = sourcePath.trim().length > 0 && destPath.trim().length > 0;
  const isMtpActive =
    sourcePath.includes("/gvfs/mtp:") || destPath.includes("/gvfs/mtp:");

  const compareBadgeLabel =
    compareMethod === "sizeOnly"
      ? "Size Only"
      : compareMethod === "contentHash"
        ? "BLAKE3"
        : "Fast";

  const scanPhaseLabel =
    scanProgress?.phase === "scanningSource"
      ? "Source"
      : scanProgress?.phase === "scanningDestination"
        ? "Dest"
        : scanProgress?.phase === "hashing"
          ? "BLAKE3"
          : "Scanning";

  const statusBarState = isSyncing
    ? {
        dot: "bg-amber-400 animate-pulse",
        text:
          syncProgress?.stage === "flushing"
            ? "Flushing OS buffers to drive..."
            : syncProgress?.stage === "deleting"
              ? `Removing orphans (${syncProgress.completedFiles}/${syncProgress.totalFiles})`
              : `Syncing (${syncProgress?.completedFiles ?? 0}/${syncProgress?.totalFiles ?? 0})`,
      }
    : isScanning
      ? {
          dot: "bg-sky-400 animate-pulse",
          text: `Scanning ${scanPhaseLabel} (${scanProgress?.filesScanned.toLocaleString() ?? 0} files)`,
        }
      : errorBanner
        ? { dot: "bg-rose-500", text: "Attention required" }
        : scanResult
          ? {
              dot: "bg-emerald-400",
              text: `Diff ready · ${scanResult.entries.length.toLocaleString()} files scanned`,
            }
          : { dot: "bg-neutral-500", text: "Ready" };

  return (
    <div className="flex h-screen flex-col bg-[#0D0D0D] text-neutral-100">
      {/* Header: Logo Top-Left · Safe Copy / Mirror Center · Scan + Settings Right */}
      <header className="grid grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-neutral-800/90 bg-[#141414] px-4 py-2.5">
        {/* Left: Logo + Brand Name */}
        <div className="flex items-center gap-2.5">
          <BroSyncLogo className="h-7 w-7" />
          <h1 className="text-[15px] font-bold tracking-tight text-white">BroSync</h1>
        </div>

        {/* Center: Mode Toggle (Green Safe Copy / Red Mirror) + Compare Pill */}
        <div className="flex items-center justify-center gap-2">
          <div className="inline-flex rounded-md border border-neutral-800 bg-[#0B0B0B] p-0.5 text-xs">
            <button
              type="button"
              disabled={busy}
              onClick={() => handleSyncModeChange("safeCopy")}
              className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 font-semibold transition-colors ${
                syncMode === "safeCopy"
                  ? "bg-emerald-600 text-white shadow-sm"
                  : "text-neutral-400 hover:text-emerald-300"
              }`}
            >
              <ShieldCheck
                className={`h-3.5 w-3.5 ${syncMode === "safeCopy" ? "text-white" : "text-emerald-500/80"}`}
              />
              Safe Copy
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => handleSyncModeChange("mirror")}
              className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 font-semibold transition-colors ${
                syncMode === "mirror"
                  ? "bg-rose-600 text-white shadow-sm"
                  : "text-neutral-400 hover:text-rose-300"
              }`}
            >
              <AlertTriangle
                className={`h-3.5 w-3.5 ${syncMode === "mirror" ? "text-white" : "text-rose-500/80"}`}
              />
              Mirror
            </button>
          </div>

          <button
            type="button"
            disabled={busy}
            onClick={() => setSettingsOpen(true)}
            title="Change comparison method and ignore rules in Settings"
            className="rounded-md border border-neutral-800 bg-[#1A1A1A] px-2.5 py-1 text-[11px] font-medium text-neutral-300 hover:border-neutral-700 hover:text-white disabled:opacity-50"
          >
            {compareBadgeLabel}
            {customIgnorePatterns.length > 0 && ` · +${customIgnorePatterns.length} ignore`}
          </button>
        </div>

        {/* Right: Scan Action + Settings Button */}
        <div className="flex items-center justify-end gap-2">
          {isScanning && scanProgress && (
            <div className="flex max-w-[180px] items-center gap-1.5 text-xs text-neutral-300">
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
            <button
              type="button"
              disabled={!canScan || busy}
              onClick={() => void handleScan()}
              className="inline-flex items-center gap-1.5 rounded-md bg-neutral-100 px-3.5 py-1.5 text-xs font-semibold text-neutral-950 shadow-sm hover:bg-white disabled:cursor-not-allowed disabled:opacity-35"
            >
              <ScanSearch className="h-3.5 w-3.5" />
              Scan &amp; Compare
            </button>
          )}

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

      {/* Contextual Banners */}
      {syncMode === "mirror" && (
        <div className="flex items-center gap-2 border-b border-rose-500/25 bg-rose-500/10 px-4 py-1.5 text-xs text-rose-200">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-rose-400" />
          <span>
            <strong>Mirror Mode active:</strong> Selected{" "}
            <span className="font-semibold text-rose-300">Destination-Only</span> files will be
            removed from Destination ({useTrash ? "moved to Linux Trash" : "permanent delete"}).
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
            Pick folders or tap a detected USB drive / Android MTP device in the split panel below,
            then click <strong className="text-neutral-200">Scan &amp; Compare</strong> to review
            every change before copying.
          </p>
        </main>
      )}

      {/* Bottom Splitview Panel: Source <-> Destination + Detected Devices */}
      <PathSelectorBar
        sourcePath={sourcePath}
        destPath={destPath}
        drives={drives}
        loadingDrives={loadingDrives}
        disabled={busy}
        onSourceChange={(p) => {
          setSourcePath(p);
          setScanResult(null);
        }}
        onDestChange={(p) => {
          setDestPath(p);
          setScanResult(null);
        }}
        onBrowseSource={() => void handleBrowseSource()}
        onBrowseDest={() => void handleBrowseDest()}
        onSwapPaths={handleSwapPaths}
        onRefreshDrives={() => void refreshDrives()}
      />

      {/* Action Footer Bar (shown once a diff result is ready) */}
      {scanResult && (
        <SyncFooterBar
          selectedCopyCount={selectionStats.copyCount}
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

      {/* Always-Visible Slim Footer Status Bar */}
      <div className="flex items-center justify-between gap-4 border-t border-neutral-800/90 bg-[#090909] px-4 py-1 text-[11px] text-neutral-400 select-none">
        <div className="flex min-w-0 items-center gap-3">
          <span className="inline-flex items-center gap-1.5 text-neutral-300">
            <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusBarState.dot}`} />
            <span className="truncate">{statusBarState.text}</span>
          </span>
          <span className="text-neutral-700">|</span>
          <span
            className={`font-medium ${
              syncMode === "mirror" ? "text-rose-400" : "text-emerald-400"
            }`}
          >
            {syncMode === "mirror" ? "Mirror" : "Safe Copy"}
          </span>
          <span className="text-neutral-700">·</span>
          <span>Compare: {compareBadgeLabel}</span>
        </div>

        <div className="flex shrink-0 items-center gap-3">
          <span>
            {drives.length === 1 ? "1 device" : `${drives.length} devices`}
          </span>
          {scanResult && scanResult.destTotalBytes > 0 && (
            <>
              <span className="text-neutral-700">|</span>
              <span>
                Dest {scanResult.destFsType}: {formatBytes(scanResult.destFreeBytes)} free
              </span>
            </>
          )}
          <span className="text-neutral-700">|</span>
          <span className="font-mono text-neutral-500">v0.1.0</span>
        </div>
      </div>

      {/* Modals */}
      <SettingsModal
        open={settingsOpen}
        syncMode={syncMode}
        compareMethod={compareMethod}
        useTrash={useTrash}
        defaultIgnorePatterns={defaultIgnorePatterns}
        customIgnorePatterns={customIgnorePatterns}
        disabled={busy}
        onSyncModeChange={handleSyncModeChange}
        onCompareMethodChange={setCompareMethod}
        onUseTrashChange={setUseTrash}
        onCustomIgnoreChange={setCustomIgnorePatterns}
        onClose={() => setSettingsOpen(false)}
      />

      <MirrorConfirmModal
        open={mirrorModalOpen}
        deleteCount={selectionStats.deleteCount}
        deleteBytes={selectionStats.deleteBytes}
        copyCount={selectionStats.copyCount}
        useTrash={useTrash}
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
          void handleScan();
        }}
        onClose={() => setProgressModalOpen(false)}
      />
    </div>
  );
}
