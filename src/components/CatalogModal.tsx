import { useEffect, useState } from "react";
import {
  Copy,
  Database,
  HardDrive,
  Loader2,
  RefreshCw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { formatBytes, formatDate } from "../lib/format";
import {
  findCrossDriveDuplicates,
  indexDriveNow,
  listCatalogDrives,
  removeCatalogDrive,
  searchCatalog,
} from "../lib/tauri";
import type {
  CatalogDriveRecord,
  CatalogSearchHit,
  CrossDriveDuplicateGroup,
  DriveInfo,
} from "../types/brosync";

interface CatalogModalProps {
  open: boolean;
  liveDrives: DriveInfo[];
  onClose: () => void;
}

type CatalogTab = "search" | "drives" | "duplicates";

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

  const handleRemoveDrive = async (uuid: string) => {
    await removeCatalogDrive(uuid);
    await refreshDrives();
  };

  const indexableLiveDrives = liveDrives.filter((d) => Boolean(d.uuid));

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4">
      <div className="flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[#141414] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-neutral-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Database className="h-4 w-4 text-neutral-300" />
            <h2 className="text-sm font-semibold text-neutral-100">
              Offline Drive Catalog (SQLite FTS5)
            </h2>
            <span className="rounded bg-neutral-800 px-1.5 py-0.5 text-[10px] font-medium text-neutral-300">
              {catalogDrives.length} drives indexed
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

        {/* Tab Strip */}
        <div className="flex items-center gap-1 border-b border-neutral-800 bg-[#101010] px-5 py-2 text-xs">
          {(
            [
              { id: "search", label: "Offline Search", icon: Search },
              { id: "drives", label: `Registered Drives (${catalogDrives.length})`, icon: HardDrive },
              { id: "duplicates", label: "Cross-Drive Duplicates", icon: Copy },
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
                    className="w-full rounded-md border border-neutral-800 bg-[#0A0A0A] py-2 pl-9 pr-3 text-xs text-neutral-100 placeholder-neutral-500 focus:border-neutral-400 focus:outline-none"
                  />
                </div>
                <select
                  value={driveFilter}
                  onChange={(e) => setDriveFilter(e.target.value)}
                  className="cursor-pointer rounded-md border border-neutral-800 bg-[#0A0A0A] py-2 pl-2.5 pr-8 text-xs text-neutral-200 focus:border-neutral-400 focus:outline-none"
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
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[#0D0D0D] p-8 text-center text-neutral-500">
                  Type a filename or folder keyword above to search across all indexed external
                  drives—even when they are unplugged.
                </div>
              ) : hits.length === 0 ? (
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[#0D0D0D] p-8 text-center text-neutral-500">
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
                      className="flex items-center justify-between gap-3 rounded-lg border border-neutral-800 bg-[#101010] px-3 py-2"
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
              {/* Index Connected Drive Action */}
              {indexableLiveDrives.length > 0 && (
                <div className="rounded-lg border border-neutral-800 bg-[#101010] p-3">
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
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[#0D0D0D] p-8 text-center text-neutral-500">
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
                        className="flex items-center justify-between gap-4 rounded-lg border border-neutral-800 bg-[#101010] p-3"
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
                            className="rounded-md border border-neutral-800 bg-[#141414] p-1.5 text-neutral-500 hover:border-rose-500/40 hover:text-rose-400"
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
                <div className="rounded-lg border border-dashed border-neutral-800 bg-[#0D0D0D] p-8 text-center text-neutral-500">
                  No duplicate files (&gt;= 1 MB) detected across multiple indexed drives.
                </div>
              ) : (
                duplicates.map((group) => (
                  <div
                    key={`${group.fileName}-${group.sizeBytes}`}
                    className="rounded-lg border border-neutral-800 bg-[#101010] p-3"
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
        </div>
      </div>
    </div>
  );
}
