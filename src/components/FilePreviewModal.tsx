import { Eye, Loader2, X } from "lucide-react";
import { formatBytes, formatDate } from "../lib/format";
import type { FilePreviewResult } from "../types/brosync";

interface FilePreviewModalProps {
  open: boolean;
  relativePath: string;
  loading: boolean;
  preview: FilePreviewResult | null;
  error: string | null;
  onClose: () => void;
}

export function FilePreviewModal({
  open,
  relativePath,
  loading,
  preview,
  error,
  onClose,
}: FilePreviewModalProps) {
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4">
      <div className="flex max-h-[86vh] w-full max-w-4xl flex-col overflow-hidden rounded-xl border border-neutral-800 bg-[var(--bg-header)] shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-neutral-800 px-5 py-3.5">
          <div className="flex min-w-0 items-center gap-2.5">
            <Eye className="h-4 w-4 shrink-0 text-sky-400" />
            <h2 className="truncate font-mono text-xs font-semibold text-neutral-100">
              {relativePath}
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-md p-1 text-neutral-400 hover:bg-neutral-800 hover:text-neutral-50"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-xs">
          {loading ? (
            <div className="flex items-center justify-center gap-2 py-12 text-neutral-400">
              <Loader2 className="h-4 w-4 animate-spin" />
              Loading preview...
            </div>
          ) : error ? (
            <div className="rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-rose-200">
              {error}
            </div>
          ) : preview ? (
            <div className="space-y-4">
              {/* Metadata Strip */}
              <div className="grid grid-cols-2 gap-3 rounded-lg border border-neutral-800 bg-[var(--bg-canvas)] p-3">
                <div>
                  <div className="text-[10px] font-semibold uppercase tracking-wider text-emerald-400">
                    Source (Incoming)
                  </div>
                  <div className="mt-1 font-mono text-[11px] text-neutral-200">
                    {preview.srcSize != null ? formatBytes(preview.srcSize) : "Not in Source"}
                  </div>
                  <div className="text-[10px] text-neutral-500">
                    {preview.srcMtime != null ? formatDate(preview.srcMtime) : "—"}
                  </div>
                </div>
                <div className="border-l border-neutral-800 pl-3">
                  <div className="text-[10px] font-semibold uppercase tracking-wider text-neutral-400">
                    Destination (Current)
                  </div>
                  <div className="mt-1 font-mono text-[11px] text-neutral-300">
                    {preview.dstSize != null ? formatBytes(preview.dstSize) : "Not in Destination"}
                  </div>
                  <div className="text-[10px] text-neutral-500">
                    {preview.dstMtime != null ? formatDate(preview.dstMtime) : "—"}
                  </div>
                </div>
              </div>

              {preview.note && (
                <div className="rounded-md border border-neutral-800 bg-[var(--bg-header)] px-3 py-2 text-[11px] text-neutral-400">
                  {preview.note}
                </div>
              )}

              {/* Image side-by-side */}
              {preview.kind === "image" && (
                <div className="grid grid-cols-2 gap-3">
                  <div className="rounded-lg border border-neutral-800 bg-[var(--bg-input)] p-3 text-center">
                    <div className="mb-2 text-[10px] font-semibold uppercase text-emerald-400">
                      Source Preview
                    </div>
                    {preview.srcImageDataUrl ? (
                      <img
                        src={preview.srcImageDataUrl}
                        alt="Source preview"
                        className="mx-auto max-h-72 rounded object-contain"
                      />
                    ) : (
                      <div className="py-12 text-neutral-600">Unavailable</div>
                    )}
                  </div>
                  <div className="rounded-lg border border-neutral-800 bg-[var(--bg-input)] p-3 text-center">
                    <div className="mb-2 text-[10px] font-semibold uppercase text-neutral-400">
                      Destination Preview
                    </div>
                    {preview.dstImageDataUrl ? (
                      <img
                        src={preview.dstImageDataUrl}
                        alt="Destination preview"
                        className="mx-auto max-h-72 rounded object-contain"
                      />
                    ) : (
                      <div className="py-12 text-neutral-600">Unavailable</div>
                    )}
                  </div>
                </div>
              )}

              {/* Text line diff */}
              {preview.kind === "text" && (
                <div className="overflow-x-auto rounded-lg border border-neutral-800 bg-[var(--bg-input)] font-mono text-[11px] leading-relaxed">
                  {preview.diffLines.length === 0 ? (
                    <div className="p-4 text-center text-neutral-500">Empty file.</div>
                  ) : (
                    preview.diffLines.map((line, idx) => (
                      <div
                        key={idx}
                        className={`flex gap-2 px-3 py-0.5 whitespace-pre ${
                          line.kind === "added"
                            ? "bg-emerald-500/12 text-emerald-200"
                            : line.kind === "removed"
                              ? "bg-rose-500/12 text-rose-200"
                              : "text-neutral-400"
                        }`}
                      >
                        <span className="w-3 shrink-0 select-none opacity-70">
                          {line.kind === "added" ? "+" : line.kind === "removed" ? "-" : " "}
                        </span>
                        <span>{line.text}</span>
                      </div>
                    ))
                  )}
                </div>
              )}
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}
