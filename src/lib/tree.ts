import type { DiffEntry, DiffStatus, SyncMode } from "../types/brosync";

export interface FolderNode {
  id: string;
  name: string;
  depth: number;
  folders: Map<string, FolderNode>;
  files: DiffEntry[];
  allFilePaths: string[];
  actionablePaths: string[];
  counts: Record<DiffStatus, number>;
  totalBytes: number;
}

export type TriState = "checked" | "unchecked" | "indeterminate";

export type FlatTreeRow =
  | {
      kind: "folder";
      id: string;
      name: string;
      depth: number;
      expanded: boolean;
      fileCount: number;
      actionablePaths: string[];
      counts: Record<DiffStatus, number>;
      totalBytes: number;
      checkState: TriState;
    }
  | {
      kind: "file";
      id: string;
      depth: number;
      entry: DiffEntry;
      selectable: boolean;
      checked: boolean;
    };

export function isEntryActionable(entry: DiffEntry, mode: SyncMode): boolean {
  if (entry.compatibilityBlocking) {
    return false;
  }
  if (entry.status === "new" || entry.status === "modified" || entry.status === "moved") {
    return true;
  }
  if (entry.status === "destinationOnly") {
    return mode === "mirror";
  }
  return false;
}

function createFolderNode(id: string, name: string, depth: number): FolderNode {
  return {
    id,
    name,
    depth,
    folders: new Map(),
    files: [],
    allFilePaths: [],
    actionablePaths: [],
    counts: {
      new: 0,
      modified: 0,
      identical: 0,
      destinationOnly: 0,
      moved: 0,
    },
    totalBytes: 0,
  };
}

export function buildDiffTree(entries: DiffEntry[], mode: SyncMode): FolderNode {
  const root = createFolderNode("", "", -1);

  for (const entry of entries) {
    const parts = entry.relativePath.split("/");
    const ancestors: FolderNode[] = [root];
    let current = root;

    for (let i = 0; i < parts.length - 1; i++) {
      const seg = parts[i];
      const folderId = current.id ? `${current.id}/${seg}` : seg;
      let child = current.folders.get(seg);
      if (!child) {
        child = createFolderNode(folderId, seg, i);
        current.folders.set(seg, child);
      }
      current = child;
      ancestors.push(current);
    }

    current.files.push(entry);
    const bytes = entry.srcSize ?? entry.dstSize ?? 0;
    const actionable = isEntryActionable(entry, mode);

    for (const node of ancestors) {
      node.allFilePaths.push(entry.relativePath);
      if (actionable) {
        node.actionablePaths.push(entry.relativePath);
      }
      node.counts[entry.status] += 1;
      node.totalBytes += bytes;
    }
  }

  return root;
}

export function collectAllFolderIds(root: FolderNode): string[] {
  const ids: string[] = [];
  const walk = (node: FolderNode) => {
    for (const child of node.folders.values()) {
      ids.push(child.id);
      walk(child);
    }
  };
  walk(root);
  return ids;
}

export function flattenVisibleTree(
  root: FolderNode,
  expandedFolders: Set<string>,
  selectedPaths: Set<string>,
  mode: SyncMode,
): FlatTreeRow[] {
  const rows: FlatTreeRow[] = [];

  const visit = (node: FolderNode) => {
    const sortedFolders = Array.from(node.folders.values()).sort((a, b) =>
      a.name.localeCompare(b.name, undefined, { sensitivity: "base" }),
    );

    for (const folder of sortedFolders) {
      const expanded = expandedFolders.has(folder.id);
      let selectedCount = 0;
      for (const path of folder.actionablePaths) {
        if (selectedPaths.has(path)) {
          selectedCount += 1;
        }
      }
      let checkState: TriState = "unchecked";
      if (folder.actionablePaths.length > 0 && selectedCount === folder.actionablePaths.length) {
        checkState = "checked";
      } else if (selectedCount > 0) {
        checkState = "indeterminate";
      }

      rows.push({
        kind: "folder",
        id: folder.id,
        name: folder.name,
        depth: folder.depth,
        expanded,
        fileCount: folder.allFilePaths.length,
        actionablePaths: folder.actionablePaths,
        counts: folder.counts,
        totalBytes: folder.totalBytes,
        checkState,
      });

      if (expanded) {
        visit(folder);
      }
    }

    const sortedFiles = [...node.files].sort((a, b) =>
      a.fileName.localeCompare(b.fileName, undefined, { sensitivity: "base" }),
    );
    const fileDepth = node.depth + 1;

    for (const entry of sortedFiles) {
      const selectable = isEntryActionable(entry, mode);
      rows.push({
        kind: "file",
        id: entry.relativePath,
        depth: fileDepth,
        entry,
        selectable,
        checked: selectable && selectedPaths.has(entry.relativePath),
      });
    }
  };

  visit(root);
  return rows;
}
