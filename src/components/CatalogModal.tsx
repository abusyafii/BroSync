import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Database,
  Download,
  HardDrive,
  Loader2,
  RefreshCw,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { formatBytes, formatDate, formatDuration } from "../lib/format";
import {
  cancelOperation,
  exportScrubReport,
  findCrossDriveDuplicates,
  indexDriveNow,
  listCatalogDrives,
  pickExportPath,
  removeCatalogDrive,
  searchCatalog,
  verifyDriveIntegrity,
} from "../lib/tauri";
import type {
  CatalogDriveRecord,
  CatalogSearchHit,
  CrossDriveDuplicateGroup,
  DriveInfo,
  DriveScrubReport,
  ScrubProgressEvent,
} from "../types/brosync";

interface CatalogModalProps {
  open: boolean;
  liveDrives: DriveInfo[];
  onClose: () => void;
}

type CatalogTab = "search" | "drives" | "duplicates" | "integrity";

export function CatalogModal({ open, liveDrives, onClose }: CatalogModalProps) {
  const [tab, setTab] = useState<CatalogTab>("search");
  const [catalogDrives, setCatalogDrives] = useState<CatalogDriveRecord[]>([]);
  const [query, setQuery] = useState("");
  const [driveFilter, setDriveFilter] = useState<string>("");
  const [hits, setHits] = useState<CatalogSearchHit[]>([]);
  const [searching, setSearching] = useState(false);

  const [duplicates, setDuplicates] = useState<CrossDriveDuplicateGroup[]>([]);
  const [loadingDupes, setLoadingDupes] = useState(false);

  const [indexingMount, setIndexingMount] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ type: "success" | "error"; text: string } | null>(null);

  // Cold-storage Integrity Audit (Bit-Rot Scrub) state
  const [seedHashes, setSeedHashes] = useState(true);
  const [scrubbingUuid, setScrubbingUuid] = useState<string | null>(null);
  const [scrubProgress, setScrubProgress] = useState<ScrubProgressEvent | null>(null);
  const [scrubReport, setScrubReport] = useState<DriveScrubReport | null>(null);

  const refreshDrives = async () => {
    try {
      const list = await listCatalogDrives();
      setCatalogDrives(list);
    } catch (err) {
      setNotice({ type: "error", text: typeof err === "string" ? err : String(err) });
    }
  };

  useEffect(() => {
    if (open) {
      setNotice(null);
      void refreshDrives();
    }
  }, [open]);

  // Live FTS5 search
  useEffect(() => {
    if (!open || tab !== "search") return;
    const trimmed = query.trim();
    if (!trimmed) {
      setHits([]);
      return;
    }
    const timer = window.setTimeout(() => {
      setSearching(true);
      void searchCatalog(trimmed, driveFilter || null)
        .then(setHits)
        .catch((err) =>
          setNotice({ type: "error", text: typeof err === "string" ? err : String(err) }),
        )
        .finally(() => setSearching(false));
    }, 120);
    return () => window.clearTimeout(timer);
  }, [open, tab, query, driveFilter]);

  useEffect(() => {
    if (!open || tab !== "duplicates") return;
    setLoadingDupes(true);
    void findCrossDriveDuplicates(1024 * 1024)
      .then(setDuplicates)
      .catch((err) =>
        setNotice({ type: "error", text: typeof err === "string" ? err : String(err) }),
      )
      .finally(() => setLoadingDupes(false));
  }, [open, tab]);

  if (!open) return null;

  const handleIndexDrive = async (mountPoint: string, name: string) => {
    setIndexingMount(mountPoint);
    setNotice(null);
    try {
      const count = await indexDriveNow(mountPoint);
      setNotice({ type: "success", text: `Indexed ${count.toLocaleString()} files from '${name}'.` });
      await refreshDrives();
    } catch (err) {
      setNotice({
        type: "error",
        text: `Indexing failed: ${typeof err === "string" ? err : String(err)}`,
      });
    } finally {
      setIndexingMount(null);
    }
  };

  const handleScrubDrive = async (drive: CatalogDriveRecord) => {
    if (!drive.currentMountPoint || scrubbingUuid) return;
    setScrubbingUuid(drive.uuid);
    setScrubProgress(null);
    setScrubReport(null);
    setNotice(null);
    try {
      const rep = await verifyDriveIntegrity(
        drive.uuid,
        drive.label,
        drive.currentMountPoint,
        seedHashes,
        (evt) => setScrubProgress(evt),
      );
      setScrubReport(rep);
    } catch (err) {
      setNotice({
        type: "error",
        text: `Integrity audit failed: ${typeof err === "string" ? err : String(err)}`,
      });
    } finally {
      setScrubbingUuid(null);
    }
  };

  const handleRemoveDrive = async (uuid: string) => {
    await removeCatalogDrive(uuid);
    await refreshDrives();
  };

  const indexableLiveDrives = liveDrives.filter((d) => Boolean(d.uuid));
  const onlineCatalogDrives = catalogDrives.filter((d) => d.isOnline && d.currentMountPoint);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Database className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">
              Offline Drive Catalog &amp; Integrity Audit
            </h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {catalogDrives.length} drives indexed
            </span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Tab Strip */}
        <div className="flex flex-wrap items-center gap-1 border-b border-neutral-800 bg-[var(--bg-header)] px-5 py-2 text-xs">
          {(
            [
              { id: "search", label: "Offline Search", icon: Search },
              { id: "drives", label: `Registered Drives (${catalogDrives.length})`, icon: HardDrive },
              { id: "duplicates", label: "Cross-Drive Duplicates", icon: Copy },
              { id: "integrity", label: "Bit-Rot Integrity Audit", icon: ShieldCheck },
            ] as const
          ).map((t) => {
            const Icon = t.icon;
            const active = tab === t.id;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 font-medium transition-colors ${
                  active
                    ? "bg-neutral-200 text-neutral-950"
                    : "text-neutral-400 hover:bg-neutral-800 hover:text-neutral-200"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {t.label}
              </button>
            );
          })}
        </div>

        {notice && (
          <div
            className={`border-b border-neutral-800 px-5 py-1.5 text-xs ${
              notice.type === "error"
                ? "bg-rose-500/10 text-rose-300"
                : "bg-neutral-900 text-emerald-300"
            }`}
          >
            {notice.text}
          </div>
        )}

        {/* Tab Content */}
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-xs">
          {tab === "search" && (
            <div className="space-y-3">
              <div className="flex items-center gap-2">
                <div className="relative flex-1">
                  <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-neutral-500" />
                  <input
                    type="text"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder="Search files across all unplugged drives (e.g. Client_Final_Render.mov, invoice_2026)..."
                    className="w-full rounded-md border border-neutral-800 bg-[var(--bg-input)] py-2 pl-9 pr-3 text-xs text-neutral-100 placeholder-neutral-500 focus:border-neutral-400 focus:outline-none"
                  />
                </div>
                <select
                  value={driveFilter}
                  onChange={(e) => setDriveFilter(e.target.value)}
                  className="cursor-pointer rounded-md border border-neutral-800 bg-[var(--bg-input)] py-2 pl-2.5 pr-8 text-xs text-neutral-200 focus:border-neutral-400 focus:outline-none"
                >
                  <option value="">All drives</option>
                  {catalogDrives.map((d) => (
                    <option key={d.uuid} value={d.uuid}>
                      {d.label} ({d.isOnline ? "Online" : "Offline"})
                    </option>
                  ))}
                </select>
              </div>

              {searching ? (
                <div className="flex items-center justify-center gap-2 py-8 text-neutral-400">
                  <Loader2 className="h-4 w-4 animate-spin" /> Searching FTS5 catalog...
                </div>
              ) : !query.trim() ? (
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
                  Type a filename or folder keyword above to search across all indexed external
                  drives—even when they are unplugged.
                </div>
              ) : hits.length === 0 ? (
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
                  No matching files found for &ldquo;{query}&rdquo;.
                </div>
              ) : (
                <div className="space-y-1.5">
                  <div className="text-[11px] text-neutral-500">
                    Showing {hits.length} matches
                  </div>
                  {hits.map((h, idx) => (
                    <div
                      key={`${h.driveUuid}-${h.relativePath}-${idx}`}
                      className="flex items-center justify-between gap-3 rounded-lg border border-neutral-800 bg-[var(--bg-header)] px-3 py-2"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="truncate font-semibold text-neutral-100">
                            {h.fileName}
                          </span>
                          <span
                            className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                              h.driveOnline
                                ? "bg-emerald-500/15 text-emerald-300"
                                : "bg-neutral-800 text-neutral-400"
                            }`}
                          >
                            <span
                              className={`h-1.5 w-1.5 rounded-full ${
                                h.driveOnline ? "bg-emerald-400" : "bg-neutral-500"
                              }`}
                            />
                            {h.driveLabel}
                          </span>
                        </div>
                        <div className="mt-0.5 truncate font-mono text-[11px] text-neutral-400">
                          {h.rootSubpath ? `${h.rootSubpath}/${h.relativePath}` : h.relativePath}
                        </div>
                      </div>
                      <div className="shrink-0 text-right font-mono text-[11px] text-neutral-400">
                        <div className="text-neutral-200">{formatBytes(h.sizeBytes)}</div>
                        <div className="text-[10px] text-neutral-500">{formatDate(h.mtime)}</div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {tab === "drives" && (
            <div className="space-y-4">
              {indexableLiveDrives.length > 0 && (
                <div className="rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3">
                  <div className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-neutral-400">
                    Index Connected Drive Now
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {indexableLiveDrives.map((d) => {
                      const busy = indexingMount === d.mountPoint;
                      return (
                        <button
                          key={d.mountPoint}
                          type="button"
                          disabled={indexingMount !== null}
                          onClick={() => void handleIndexDrive(d.mountPoint, d.name)}
                          className="inline-flex items-center gap-1.5 rounded-md border border-neutral-700 bg-neutral-800 px-3 py-1.5 text-xs font-medium text-neutral-100 hover:bg-neutral-700 disabled:opacity-45"
                        >
                          {busy ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <RefreshCw className="h-3.5 w-3.5" />
                          )}
                          Index {d.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {catalogDrives.length === 0 ? (
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
                  No drives indexed yet. Drives are indexed automatically after every backup, or
                  click &ldquo;Index Connected Drive Now&rdquo; above.
                </div>
              ) : (
                <div className="space-y-2">
                  {catalogDrives.map((d) => {
                    const usedPct =
                      d.totalBytes > 0
                        ? Math.min(
                            100,
                            Math.round(((d.totalBytes - d.lastFreeBytes) / d.totalBytes) * 100),
                          )
                        : 0;
                    return (
                      <div
                        key={d.uuid}
                        className="flex items-center justify-between gap-4 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <HardDrive className="h-4 w-4 text-neutral-300" />
                            <span className="font-semibold text-neutral-100">{d.label}</span>
                            <span
                              className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                                d.isOnline
                                  ? "bg-emerald-500/15 text-emerald-300"
                                  : "bg-neutral-800 text-neutral-400"
                              }`}
                            >
                              <span
                                className={`h-1.5 w-1.5 rounded-full ${
                                  d.isOnline ? "bg-emerald-400" : "bg-neutral-500"
                                }`}
                              />
                              {d.isOnline ? "Online" : "Offline"}
                            </span>
                            <span className="rounded bg-neutral-900 px-1.5 py-0.5 font-mono text-[10px] uppercase text-neutral-400">
                              {d.fsType}
                            </span>
                          </div>

                          <div className="mt-1.5 flex flex-wrap items-center gap-3 text-[11px] text-neutral-400">
                            <span>
                              <strong className="text-neutral-200">
                                {d.fileCount.toLocaleString()}
                              </strong>{" "}
                              files ({formatBytes(d.indexedBytes)})
                            </span>
                            <span>·</span>
                            <span>Last seen: {formatDate(d.lastSeenAt)}</span>
                            <span>·</span>
                            <span className="font-mono text-[10px] text-neutral-500">
                              UUID: {d.uuid}
                            </span>
                          </div>

                          {d.totalBytes > 0 && (
                            <div className="mt-2 flex items-center gap-2">
                              <div className="h-1.5 w-40 overflow-hidden rounded-full bg-neutral-800">
                                <div
                                  className="h-full bg-neutral-300"
                                  style={{ width: `${usedPct}%` }}
                                />
                              </div>
                              <span className="text-[10px] text-neutral-400">
                                {formatBytes(d.lastFreeBytes)} free of {formatBytes(d.totalBytes)}
                              </span>
                            </div>
                          )}
                        </div>

                        <div className="flex shrink-0 items-center gap-1.5">
                          {d.currentMountPoint && (
                            <button
                              type="button"
                              disabled={indexingMount !== null}
                              onClick={() => void handleIndexDrive(d.currentMountPoint!, d.label)}
                              className="rounded-md border border-neutral-700 bg-neutral-800 px-2.5 py-1 text-[11px] font-medium text-neutral-200 hover:bg-neutral-700 disabled:opacity-40"
                            >
                              Re-index
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => void handleRemoveDrive(d.uuid)}
                            title="Remove drive from offline catalog"
                            className="rounded-md border border-neutral-800 bg-[var(--bg-header)] p-1.5 text-neutral-500 hover:border-rose-500/40 hover:text-rose-400"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {tab === "duplicates" && (
            <div className="space-y-3">
              {loadingDupes ? (
                <div className="flex items-center justify-center gap-2 py-8 text-neutral-400">
                  <Loader2 className="h-4 w-4 animate-spin" /> Scanning catalog for cross-drive
                  duplicates...
                </div>
              ) : duplicates.length === 0 ? (
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[var(--bg-canvas)] p-8 text-center text-neutral-500">
                  No duplicate files (&gt;= 1 MB) detected across multiple indexed drives.
                </div>
              ) : (
                duplicates.map((group) => (
                  <div
                    key={`${group.fileName}-${group.sizeBytes}`}
                    className="rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-neutral-100">{group.fileName}</span>
                      <span className="font-mono text-[11px] text-amber-300">
                        {formatBytes(group.sizeBytes)} × {group.locations.length} copies
                      </span>
                    </div>
                    <div className="mt-2 space-y-1">
                      {group.locations.map((loc, idx) => (
                        <div
                          key={`${loc.driveUuid}-${loc.relativePath}-${idx}`}
                          className="flex items-center gap-2 font-mono text-[11px] text-neutral-400"
                        >
                          <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] text-neutral-200">
                            {loc.driveLabel}
                          </span>
                          <span className="truncate">
                            {loc.rootSubpath
                              ? `${loc.rootSubpath}/${loc.relativePath}`
                              : loc.relativePath}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                ))
              )}
            </div>
          )}

          {tab === "integrity" && (
            <div className="space-y-4">
              <div className="rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3.5">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="font-semibold text-neutral-100">
                      Cold-Storage Bit-Rot Audit (BLAKE3 Scrub)
                    </div>
                    <p className="mt-0.5 text-[11px] text-neutral-400">
                      Re-reads indexed files on a connected external drive and checks BLAKE3
                      digests to detect silent data corruption without modifying any files.
                    </p>
                  </div>
                </div>

                <label className="mt-3 flex cursor-pointer items-center gap-2 text-[11px] text-neutral-300">
                  <input
                    type="checkbox"
                    checked={seedHashes}
                    disabled={scrubbingUuid !== null}
                    onChange={(e) => setSeedHashes(e.target.checked)}
                    className="h-3.5 w-3.5 accent-neutral-200"
                  />
                  <span>
                    Seed baseline BLAKE3 checksums for files not yet hashed (recommended on first
                    audit)
                  </span>
                </label>

                <div className="mt-3 flex flex-wrap gap-2">
                  {onlineCatalogDrives.length === 0 ? (
                    <span className="text-[11px] text-neutral-500">
                      Connect and index an external drive first to run a BLAKE3 integrity scrub.
                    </span>
                  ) : (
                    onlineCatalogDrives.map((d) => {
                      const active = scrubbingUuid === d.uuid;
                      return (
                        <button
                          key={d.uuid}
                          type="button"
                          disabled={scrubbingUuid !== null}
                          onClick={() => void handleScrubDrive(d)}
                          className="inline-flex items-center gap-1.5 rounded-md bg-neutral-100 px-3 py-1.5 text-xs font-semibold text-neutral-950 hover:bg-neutral-50 disabled:opacity-40"
                        >
                          {active ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <ShieldCheck className="h-3.5 w-3.5" />
                          )}
                          Audit {d.label} ({d.fileCount.toLocaleString()} files)
                        </button>
                      );
                    })
                  )}
                  {scrubbingUuid && (
                    <button
                      type="button"
                      onClick={() => void cancelOperation()}
                      className="rounded-md border border-rose-500/40 bg-rose-500/15 px-3 py-1.5 text-xs font-semibold text-rose-200 hover:bg-rose-500/25"
                    >
                      Cancel Audit
                    </button>
                  )}
                </div>

                {scrubbingUuid && scrubProgress && (
                  <div className="mt-3 rounded border border-neutral-800 bg-[var(--bg-input)] p-2.5">
                    <div className="flex justify-between text-[11px] text-neutral-300">
                      <span>
                        Checked {scrubProgress.checkedFiles.toLocaleString()} /{" "}
                        {scrubProgress.totalFiles.toLocaleString()} files
                      </span>
                      {scrubProgress.corruptedSoFar > 0 && (
                        <span className="font-semibold text-rose-400">
                          {scrubProgress.corruptedSoFar} corrupted!
                        </span>
                      )}
                    </div>
                    <div className="mt-1 truncate font-mono text-[10px] text-neutral-500">
                      {scrubProgress.currentFile || "Hashing..."}
                    </div>
                  </div>
                )}
              </div>

              {scrubReport && (
                <div className="space-y-3 rounded-lg border border-neutral-800 bg-[var(--bg-header)] p-3.5">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      {scrubReport.corruptedCount > 0 ? (
                        <AlertTriangle className="h-5 w-5 text-rose-400" />
                      ) : (
                        <CheckCircle2 className="h-5 w-5 text-emerald-400" />
                      )}
                      <div>
                        <div className="font-semibold text-neutral-100">
                          {scrubReport.corruptedCount > 0
                            ? `Bit-Rot Detected on ${scrubReport.driveLabel}!`
                            : `${scrubReport.driveLabel} Passed Integrity Audit`}
                        </div>
                        <div className="text-[11px] text-neutral-400">
                          {formatBytes(scrubReport.bytesVerified)} hashed in{" "}
                          {formatDuration(scrubReport.durationMs)}
                          {scrubReport.cancelled ? " (Cancelled)" : ""}
                        </div>
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      {(["json", "txt"] as const).map((fmt) => (
                        <button
                          key={fmt}
                          type="button"
                          onClick={async () => {
                            const target = await pickExportPath(
                              `brosync-audit-${scrubReport.driveLabel}.${fmt}`,
                              fmt,
                            );
                            if (!target) return;
                            try {
                              await exportScrubReport(scrubReport, fmt, target);
                              setNotice({
                                type: "success",
                                text: `Exported audit report to ${target}`,
                              });
                            } catch (err) {
                              setNotice({
                                type: "error",
                                text: typeof err === "string" ? err : String(err),
                              });
                            }
                          }}
                          className="inline-flex items-center gap-1 rounded border border-neutral-700 bg-neutral-800 px-2 py-1 text-[10px] font-medium uppercase text-neutral-200 hover:bg-neutral-700"
                        >
                          <Download className="h-3 w-3" />
                          {fmt}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="grid grid-cols-5 gap-2 text-center">
                    <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      <div className="text-sm font-bold text-emerald-400">
                        {scrubReport.verifiedOk}
                      </div>
                      <div className="text-[10px] text-neutral-400">Verified OK</div>
                    </div>
                    <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      <div className="text-sm font-bold text-sky-400">
                        {scrubReport.newlyHashedCount}
                      </div>
                      <div className="text-[10px] text-neutral-400">Newly Hashed</div>
                    </div>
                    <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      <div className="text-sm font-bold text-rose-400">
                        {scrubReport.corruptedCount}
                      </div>
                      <div className="text-[10px] text-neutral-400">Corrupted</div>
                    </div>
                    <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      <div className="text-sm font-bold text-amber-400">
                        {scrubReport.modifiedCount}
                      </div>
                      <div className="text-[10px] text-neutral-400">Modified</div>
                    </div>
                    <div className="rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      <div className="text-sm font-bold text-neutral-300">
                        {scrubReport.missingCount}
                      </div>
                      <div className="text-[10px] text-neutral-400">Missing</div>
                    </div>
                  </div>

                  {scrubReport.issues.length > 0 && (
                    <div className="max-h-48 overflow-y-auto rounded border border-neutral-800 bg-[var(--bg-input)] p-2">
                      {scrubReport.issues.map((iss, idx) => (
                        <div
                          key={`${iss.relativePath}-${idx}`}
                          className="border-b border-neutral-800/70 py-1.5 last:border-b-0"
                        >
                          <div className="flex items-center gap-2">
                            <span
                              className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                                iss.status === "corrupted"
                                  ? "bg-rose-500/20 text-rose-300"
                                  : iss.status === "modified"
                                    ? "bg-amber-500/20 text-amber-300"
                                    : "bg-neutral-800 text-neutral-300"
                              }`}
                            >
                              {iss.status}
                            </span>
                            <span className="truncate font-mono text-neutral-200">
                              {iss.relativePath}
                            </span>
                          </div>
                          <div className="mt-0.5 text-[11px] text-neutral-400">{iss.message}</div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
