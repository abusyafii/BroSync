import type { CompareMethod, SyncMode } from "../types/brosync";

const STORAGE_KEY = "brosync.mvp.preferences.v1";

export interface StoredPreferences {
  sourcePath: string;
  destPath: string;
  syncMode: SyncMode;
  compareMethod: CompareMethod;
  customIgnorePatterns: string[];
  useTrash: boolean;
}

const DEFAULT_PREFERENCES: StoredPreferences = {
  sourcePath: "",
  destPath: "",
  syncMode: "safeCopy",
  compareMethod: "fastMetadata",
  customIgnorePatterns: [],
  useTrash: true,
};

export function loadPreferences(): StoredPreferences {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_PREFERENCES;
    const parsed = JSON.parse(raw) as Partial<StoredPreferences>;
    return {
      sourcePath: typeof parsed.sourcePath === "string" ? parsed.sourcePath : "",
      destPath: typeof parsed.destPath === "string" ? parsed.destPath : "",
      syncMode: parsed.syncMode === "mirror" ? "mirror" : "safeCopy",
      compareMethod:
        parsed.compareMethod === "contentHash" || parsed.compareMethod === "sizeOnly"
          ? parsed.compareMethod
          : "fastMetadata",
      customIgnorePatterns: Array.isArray(parsed.customIgnorePatterns)
        ? parsed.customIgnorePatterns.filter((x): x is string => typeof x === "string")
        : [],
      useTrash: typeof parsed.useTrash === "boolean" ? parsed.useTrash : true,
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
