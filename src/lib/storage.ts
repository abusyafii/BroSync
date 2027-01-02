import type { CompareMethod, SymlinkPolicy, SyncMode } from "../types/brosync";

export type ThemeMode = "dark" | "light";

const STORAGE_KEY = "brosync.mvp.preferences.v1";

export interface StoredPreferences {
  theme: ThemeMode;
  syncMode: SyncMode;
  compareMethod: CompareMethod;
  customIgnorePatterns: string[];
  useTrash: boolean;
  verifyAfterCopy: boolean;
  detectMoves: boolean;
  archiveBeforeOverwrite: boolean;
  archiveMaxVersions: number;
  archiveMaxAgeDays: number;
  archiveMaxGb: number;
  throttleMbPerSec: number; // 0 = Unlimited
  parallelWorkers: number; // 0 = Auto (1 HDD / 3 SSD)
  closeToTray: boolean;
  preventSleep: boolean;
  respectIgnoreFiles: boolean;
  syncEmptyDirs: boolean;
  symlinkPolicy: SymlinkPolicy;
}

const DEFAULT_PREFERENCES: StoredPreferences = {
  theme: "dark",
  syncMode: "safeCopy",
  compareMethod: "fastMetadata",
  customIgnorePatterns: [],
  useTrash: true,
  verifyAfterCopy: false,
  detectMoves: true,
  archiveBeforeOverwrite: false,
  archiveMaxVersions: 5,
  archiveMaxAgeDays: 30,
  archiveMaxGb: 10,
  throttleMbPerSec: 0,
  parallelWorkers: 0,
  closeToTray: false,
  preventSleep: true,
  respectIgnoreFiles: false,
  syncEmptyDirs: false,
  symlinkPolicy: "skip",
};

export function loadPreferences(): StoredPreferences {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_PREFERENCES;
    const parsed = JSON.parse(raw) as Partial<StoredPreferences>;
    return {
      theme: parsed.theme === "light" ? "light" : "dark",
      syncMode: parsed.syncMode === "mirror" ? "mirror" : "safeCopy",
      compareMethod:
        parsed.compareMethod === "contentHash" || parsed.compareMethod === "sizeOnly"
          ? parsed.compareMethod
          : "fastMetadata",
      customIgnorePatterns: Array.isArray(parsed.customIgnorePatterns)
        ? parsed.customIgnorePatterns.filter((x): x is string => typeof x === "string")
        : [],
      useTrash: typeof parsed.useTrash === "boolean" ? parsed.useTrash : true,
      verifyAfterCopy:
        typeof parsed.verifyAfterCopy === "boolean" ? parsed.verifyAfterCopy : false,
      detectMoves: typeof parsed.detectMoves === "boolean" ? parsed.detectMoves : true,
      archiveBeforeOverwrite:
        typeof parsed.archiveBeforeOverwrite === "boolean"
          ? parsed.archiveBeforeOverwrite
          : false,
      archiveMaxVersions:
        typeof parsed.archiveMaxVersions === "number" && parsed.archiveMaxVersions > 0
          ? parsed.archiveMaxVersions
          : 5,
      archiveMaxAgeDays:
        typeof parsed.archiveMaxAgeDays === "number" && parsed.archiveMaxAgeDays > 0
          ? parsed.archiveMaxAgeDays
          : 30,
      archiveMaxGb:
        typeof parsed.archiveMaxGb === "number" && parsed.archiveMaxGb > 0
          ? parsed.archiveMaxGb
          : 10,
      throttleMbPerSec:
        typeof parsed.throttleMbPerSec === "number" && parsed.throttleMbPerSec >= 0
          ? parsed.throttleMbPerSec
          : 0,
      parallelWorkers:
        typeof parsed.parallelWorkers === "number" && parsed.parallelWorkers >= 0
          ? parsed.parallelWorkers
          : 0,
      closeToTray: typeof parsed.closeToTray === "boolean" ? parsed.closeToTray : false,
      preventSleep: typeof parsed.preventSleep === "boolean" ? parsed.preventSleep : true,
      respectIgnoreFiles:
        typeof parsed.respectIgnoreFiles === "boolean" ? parsed.respectIgnoreFiles : false,
      syncEmptyDirs: typeof parsed.syncEmptyDirs === "boolean" ? parsed.syncEmptyDirs : false,
      symlinkPolicy:
        parsed.symlinkPolicy === "follow" || parsed.symlinkPolicy === "preserve"
          ? parsed.symlinkPolicy
          : "skip",
    };
  } catch {
    return DEFAULT_PREFERENCES;
  }
}

export function savePreferences(prefs: StoredPreferences): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}
