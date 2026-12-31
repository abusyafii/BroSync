# BroSync — Phase 1 (MVP) Architecture & Implementation Plan

## Goal Description

Build **BroSync MVP**, a lightweight, fast, and trustworthy Linux desktop backup application built with **Tauri v2 (Rust backend + React/TypeScript + Tailwind CSS frontend)** and an **English UI**.

BroSync solves the core anxiety of manual external-drive backups: before copying or deleting a single byte, it scans both the **Source** folder (computer) and **Destination** folder (external drive), computes a structured diff, and presents a clear, virtualized visual tree of what is **New**, **Modified**, **Identical**, or **Destination-Only**. Users can inspect, filter, selectively check/uncheck items, and execute backups safely in **Safe Copy** or **Mirror** mode.

**Project Root:** `/home/abusyafii/Projects/BroSync`

### Scope & Intentional Non-Goals
- **In Scope:** Predictable, transparent **one-way backup** (`Source -> Destination`) across local folders, external drives (HDD/SSD/USB), and USB-connected **Android phones via Linux GVFS MTP** (including direct `Android -> Computer` and streaming `Android -> External HDD/SSD` without staging on local disk), with optional orphan cleanup (`Mirror`), selective execution, and external-drive safety guardrails.
- **Explicit Non-Goals (MVP & Core Philosophy):**
  - **No Two-Way / Bidirectional Sync:** BroSync intentionally avoids automated two-way merging/conflict resolution so backups remain deterministic and never overwrite newer files on the source.
  - **No ADB / Companion Mobile App:** Android backup works simply out-of-the-box over standard USB File Transfer (MTP via GVFS) with MTP-safe guardrails.
  - **No Empty-Directory Sync in MVP:** MVP tracks files (`DiffEntry` represents regular files). Parent directories are created automatically when copying files, and empty directories left behind after Mirror deletions are pruned. (An optional empty-directory sync toggle may be added later.)

---

## Prerequisites & Key Design Decisions

> [!IMPORTANT]
> **Ubuntu 22.04 System Dependencies for Tauri v2**
> Install the `-dev` headers required to compile Tauri v2 (`webkit2gtk-4.1`, `gtk+-3.0`, `librsvg-2.0`):
> ```bash
> sudo apt update && sudo apt install -y \
>   libwebkit2gtk-4.1-dev build-essential curl wget file \
>   libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
> ```

> [!IMPORTANT]
> **Core Safety & Reliability Decisions**
> 1. **External Drive Timestamp Tolerance (2s), MTP Size-Only Mode & Lazy Two-Phase BLAKE3:**
>    - FAT32/exFAT external drives store modification times with 2-second granularity. In **Fast (Metadata)** mode, files with identical size and `|src_mtime - dst_mtime| <= 2s` are treated as `Identical`.
>    - Android USB (MTP via GVFS) often reports shifted/rounded timestamps; a **Size Only** compare option is provided for fast, false-positive-free media backups from Android phones.
>    - In **Deep (BLAKE3 Hash)** mode, scanning collects metadata first; BLAKE3 hashes are computed **lazily in the diff phase only when a file exists on both sides AND has identical byte size**—never wasting I/O hashing `New`, `DestinationOnly`, or size-mismatched files.
> 2. **Atomic Copy + OS Buffer Flush (`sync_data` / `syncfs`):**
>    - Files are copied sequentially (256 KB buffer, optimal for USB HDDs & single-threaded Android MTP) to a hidden temporary file (`.brosync.<filename>.tmp`) in the destination directory, flushed via `file.sync_data()`, stamped with original `mtime`, and atomically renamed to the final filename.
>    - Streaming copy transfers directly from `Source` (e.g., Android MTP) to `Destination` (e.g., External HDD/SSD) using only the 256 KB RAM buffer—zero local staging space required.
>    - Before reporting completion, BroSync runs a **Flushing drive cache** step so the user knows OS write-back buffers have landed on the USB drive before disconnecting.
> 3. **Android MTP Detection & Guardrails:**
>    - `drives.rs` detects mounted Android phones under `/run/user/$UID/gvfs/mtp:*` alongside external block drives and surfaces them as quick-pick chips for **both Source and Destination**.
>    - When Source or Destination is an Android MTP mount, the UI displays an MTP tips banner (keep phone screen unlocked; prefer Fast Metadata or Size-Only over BLAKE3; prefer Safe Copy over Mirror).
> 4. **Stale-Diff (TOCTOU) Protection:**
>    - `SyncRequest` carries explicit per-item actions (`CopyNew`, `OverwriteModified`, `DeleteDestOnly`) tied to the latest `scan_id` snapshot (with `expected_src_size` and `expected_src_mtime`).
>    - If a file disappears or changes on disk between Scan and Execute, BroSync **never** promotes a missing `Modified` file into a `Delete` in Mirror mode; it skips the stale item with a warning.
> 5. **Drive-Disconnect Circuit Breaker:**
>    - While ordinary single-file permission errors are collected so remaining files can succeed, fatal device/mount errors (`ENODEV`, `EIO`, `EROFS`, missing destination mount) or **5 consecutive I/O failures** immediately **abort** the sync to avoid generating thousands of cascade errors or writing to an unmounted directory stub.
> 6. **Mirror Mode Guardrails & Safe Trash Handling:**
>    - Switching to **Mirror** displays a warning banner and requires a confirmation modal showing exact deletion count and bytes.
>    - Protected targets (filesystem root `/` or `$HOME` root) are blocked from Mirror deletion.
>    - By default, deleted files move to **Linux Trash** via the `trash` crate. If `.Trash-$UID` fails on an external drive or MTP mount, BroSync reports the error explicitly and **never silently falls back to permanent deletion**.
> 7. **External Filesystem Compatibility Pre-Flight (FAT32 / exFAT / NTFS):**
>    - Using `fs_type` detected from `/proc/mounts`, the differ/pre-flight warns (or blocks) before copying:
>      - Files `>= 4 GiB` onto `vfat`/`fat32`.
>      - Filenames containing Windows/FAT-illegal characters (`: * ? " < > |`) or trailing dots/spaces on FAT32/exFAT/NTFS.
>      - Case-insensitive filename collisions (e.g., `Readme.md` and `readme.md` in the same folder) targeting FAT32/exFAT/NTFS.
> 8. **Clean Cargo Workspace Decoupling from Day 1:**
>    - The pure Rust engine lives in `crates/brosync-core/` (zero Tauri dependencies) within a root Cargo workspace alongside `src-tauri/`, enabling fast `cargo test -p brosync-core` without WebKitGTK and effortless reuse by the Phase 4 CLI.

---

## Architecture Overview

### System Layers

```mermaid
flowchart TD
    subgraph UI["Frontend (React + TypeScript + Tailwind CSS)"]
        PathBar["PathSelectorBar\n(Source, Dest & External Drive Picker)"]
        Toolbar["ControlToolbar\n(Safe Copy / Mirror, Fast / BLAKE3, Ignore Rules)"]
        Summary["SummaryStrip\n(New / Modified / Identical / Dest-Only + Warnings)"]
        Tree["DiffTreeView\n(Virtualized Tree + Tri-State Checkboxes)"]
        Footer["SyncFooterBar & ProgressModal\n(Atomic Free-Space Check, Live Progress, Retry Failed)"]
    end

    subgraph IPC["Tauri v2 IPC Bridge"]
        Cmds["Invoke Commands\nlist_mounted_drives | get_disk_space\nscan_and_diff | execute_sync | cancel_operation"]
        Events["Streaming Channels\nscan progress | sync progress (copy / delete / flush)"]
    end

    subgraph Core["Rust Core Engine (src-tauri/src/core/)"]
        Drives["drives.rs\n(/proc/mounts octal decode + statvfs + fs_type)"]
        Ignore["ignore.rs\n(globset filter rules)"]
        Scanner["scanner.rs\n(walkdir metadata-only, skip symlinks/FIFOs/sockets)"]
        Differ["differ.rs\n(Diff Engine + Lazy BLAKE3 + FS Compat Checks)"]
        Executor["executor.rs\n(Atomic Copy, sync_data, Stale Check, Circuit Breaker, Trash)"]
    end

    UI <--> IPC
    IPC <--> Core
    Core <--> FS["Linux Filesystem & Mounted External Drives"]
```

### User Workflow

```mermaid
stateDiagram-v2
    [*] --> Idle: Launch BroSync
    Idle --> Scanning: Click "Scan & Compare"
    Scanning --> Review: Diff complete (Tree, stats & FS warnings ready)
    Scanning --> Idle: Cancelled
    Review --> Preflight: Click "Start Backup"
    Preflight --> ConfirmMirror: Mode == Mirror & deletions selected
    Preflight --> Syncing: Mode == Safe Copy (or no deletions)
    ConfirmMirror --> Syncing: User confirms deletions
    ConfirmMirror --> Review: User cancels
    Syncing --> Flushing: File ops finished (flush OS drive cache)
    Syncing --> Summary: Cancelled or Circuit Breaker aborted
    Flushing --> Summary: Drive cache flushed (Safe to disconnect)
    Summary --> Syncing: Click "Retry Failed Files" (if partial errors)
    Summary --> Review: Click "Re-scan" to verify
```

---

## Directory & Component Blueprint

```text
/home/abusyafii/Projects/BroSync/
├── README.md
├── docs/
│   ├── PLAN_MVP.md
│   └── ROADMAP_NEXT_PHASES.md
├── package.json
├── vite.config.ts
├── tsconfig.json
├── index.html
├── src/
│   ├── main.tsx
│   ├── index.css
│   ├── App.tsx
│   ├── types/brosync.ts
│   ├── lib/
│   │   ├── tauri.ts
│   │   ├── tree.ts
│   │   ├── format.ts
│   │   └── storage.ts
│   └── components/
│       ├── PathSelectorBar.tsx
│       ├── ControlToolbar.tsx
│       ├── SummaryStrip.tsx
│       ├── DiffTreeView.tsx
│       ├── SyncFooterBar.tsx
│       ├── MirrorConfirmModal.tsx
│       └── ProgressModal.tsx
├── Cargo.toml (Cargo workspace: crates/brosync-core + src-tauri)
├── crates/
│   └── brosync-core/
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── models.rs
│           ├── ignore.rs
│           ├── scanner.rs
│           ├── differ.rs
│           ├── drives.rs
│           └── executor.rs
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/default.json
    └── src/
        ├── main.rs
        ├── lib.rs
        └── commands.rs
```

---

### 1. Project Scaffolding & Tauri v2 Configuration

- **`package.json`**:
  - Dependencies: `react`, `react-dom`, `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tanstack/react-virtual`, `lucide-react`.
  - DevDependencies: `@tauri-apps/cli`, `vite`, `@vitejs/plugin-react`, `typescript`, `tailwindcss`, `@tailwindcss/vite`.
- **`src-tauri/Cargo.toml`**:
  - Core crates: `tauri = "2"`, `tauri-plugin-dialog = "2"`, `serde`, `serde_json`, `walkdir`, `globset`, `blake3`, `filetime`, `trash`, `libc`, `thiserror`, `tracing`, `tracing-subscriber`.
  - DevDependencies: `tempfile`.
- **`src-tauri/tauri.conf.json`**:
  - App name: `BroSync`, identifier: `app.brosync.desktop`, default window `1120x740` (min `860x560`).
- **`src-tauri/capabilities/default.json`**:
  - Minimal required permissions (`core:default`, `dialog:default`).

---

### 2. Rust Core Engine (`src-tauri/src/core/`)

#### `models.rs`
Strongly typed domain models serialized to TypeScript (`#[serde(rename_all = "camelCase")]`):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffStatus {
    New,             // Exists only in Source
    Modified,        // Exists in both, size/mtime/hash differs
    Identical,       // Exists in both and matches
    DestinationOnly, // Exists only in Destination (orphan)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncMode {
    SafeCopy, // Copy New & Modified; never delete DestinationOnly
    Mirror,   // Copy New & Modified; delete selected DestinationOnly
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompareMethod {
    FastMetadata, // Size + mtime (2s tolerance for FAT32/exFAT)
    SizeOnly,     // Size only (ideal for Android MTP with shifted timestamps)
    ContentHash,  // Size check first, then lazy BLAKE3 stream hash
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    ExternalDrive, // USB HDD/SSD/Flash drive
    AndroidMtp,    // Android phone mounted via Linux GVFS MTP
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncActionKind {
    CopyNew,
    OverwriteModified,
    DeleteDestOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncStage {
    Deleting,
    Copying,
    Flushing,
}
```

Additional structs:
- `DiffEntry`: `relative_path`, `file_name`, `status`, `src_size`, `dst_size`, `src_mtime`, `dst_mtime`, `default_selected`, `compatibility_issue: Option<String>`
- `DiffSummary`: counts & total bytes per `DiffStatus`, `transfer_bytes`, `required_free_bytes` (accounting for atomic-copy overhead), `scan_duration_ms`, `warning_count`
- `ScanWarning`: `kind` (`SymlinkSkipped`, `SpecialFileSkipped`, `Unreadable`, `Fat32SizeLimit`, `IllegalChar`, `CaseCollision`), `relative_path`, `message`
- `ScanRequest` / `ScanResult`: `scan_id`, `entries`, `summary`, `dest_fs_type`, `dest_free_bytes`, `dest_total_bytes`, `warnings`
- `SyncActionItem`: `relative_path`, `action: SyncActionKind`, `expected_src_size: Option<u64>`, `expected_src_mtime: Option<i64>`
- `SyncRequest`: `scan_id`, `source`, `destination`, `mode`, `use_trash`, `actions: Vec<SyncActionItem>`
- `SyncProgressEvent`: `stage: SyncStage`, `current_file`, `completed_files`, `total_files`, `bytes_transferred`, `total_bytes`, `speed_bytes_per_sec`
- `FailedItem`: `action: SyncActionItem`, `error: String`
- `SyncReport`: `copied_count`, `updated_count`, `deleted_count`, `skipped_count`, `bytes_transferred`, `duration_ms`, `cancelled`, `aborted_reason: Option<String>`, `failed_items: Vec<FailedItem>`
- `DriveInfo`: `name`, `mount_point`, `fs_type`, `total_bytes`, `free_bytes`, `is_removable`, `kind: DeviceKind`

#### `ignore.rs`
- Compiles default + custom ignore globs via `globset::GlobSet`.
- Default ignore rules: `.git`, `node_modules`, `.DS_Store`, `Thumbs.db`, `.Trash-*`, `$RECYCLE.BIN`, `.brosync.*.tmp`, `.brosync.*.part`, `.brosync.*.resume.json`, `_BroSync_Archive`.
- Skips matched directories early during traversal (`filter_entry`).

#### `scanner.rs`
- Walks directories via `walkdir::WalkDir` (`follow_links(false)`), collecting **metadata only** (size, mtime, file type)—never hashing files during initial directory walk.
- Explicitly skips non-regular special files: symlinks, FIFOs/named pipes, Unix domain sockets, and block/char device nodes (prevents infinite hangs when opening FIFOs); records skipped items and unreadable entries as structured `ScanWarning`s.
- Supports cancellation via `Arc<AtomicBool>` and throttled progress callbacks.

#### `differ.rs`
- Compares `HashMap<String, ScannedFile>` of Source vs Destination:
  - Source only → `New` (`default_selected = true`)
  - Destination only → `DestinationOnly` (`default_selected = true` only in `Mirror` mode)
  - Both present:
    - `src.size != dst.size` → `Modified`
    - Else if `ContentHash` → **lazy two-phase BLAKE3**: stream-hash both files in 64 KB chunks (with cancellation & progress reporting) and compare digests.
    - Else (`FastMetadata`) → `|src.mtime - dst.mtime| > 2` seconds → `Modified`, else `Identical`
- Runs **filesystem compatibility checks** based on destination `fs_type` (`vfat`/`fat32`, `exfat`, `ntfs`/`ntfs3`/`fuseblk`):
  - Flags files `>= 4 GiB` on FAT32 (`default_selected = false` with blocking warning).
  - Flags illegal characters (`: * ? " < > |`) and case-insensitive collisions within the same directory.
- Computes deterministic sorted entries and `DiffSummary`, including atomic-copy headroom (`required_free_bytes = net_delta + max_single_overwrite_size`).

#### `drives.rs`
- Parses `/proc/mounts` on Linux with proper **octal escape decoding** (`\040`, `\011`, `\012`, `\134`) so drive labels containing spaces (e.g., `/media/user/My Drive`) resolve accurately.
- Identifies mounted external drives (`/media`, `/run/media`, `/mnt`, or `/sys/block/<dev>/removable == 1`) as `DeviceKind::ExternalDrive`.
- Detects USB-connected Android phones mounted via Linux GVFS (`/run/user/$UID/gvfs/mtp:*`, resolving inner storage roots such as `Internal shared storage` or SD card when present) as `DeviceKind::AndroidMtp`.
- Resolves any target path to its active mount entry (longest-prefix match) to determine destination `fs_type` and mount root, plus helper `is_mtp_path(path)` for MTP-safe UI hints.
- Queries exact free/total space via `libc::statvfs` (gracefully handling MTP mounts where `statvfs` may return 0).

#### `executor.rs`
- **Path & Safety Validation:**
  - Canonicalizes paths via `fs::canonicalize` to ensure both exist, are directories, and neither is nested inside the other (even via symlinks or bind mounts).
  - Blocks dangerous Mirror targets (`/` and `$HOME` root).
- **Pre-Flight Disk Space Check:**
  - Computes required free space accounting for atomic-copy temporary headroom (`net_bytes_needed + max_single_modified_file_size`).
  - Notes that moving files to Trash on the same volume does **not** reclaim space prior to copying; only permanent deletions (if explicitly opted in) run before copies to reclaim space.
- **Stale-Diff & Mode Enforcement:**
  - Processes explicit `SyncActionItem`s only; refuses `DeleteDestOnly` actions unless `mode == SyncMode::Mirror`.
  - Verifies expected source metadata before overwriting/copying; if the source changed or vanished since scan, skips safely and logs a warning/failure rather than misclassifying it.
- **Atomic Copy Loop (Sequential Default):**
  - 256 KB buffered stream → `.brosync.<name>.tmp` → `file.sync_data()` → `filetime::set_file_mtime` → `fs::rename`, removing `.tmp` on cancel or error.
- **Mirror Deletion Loop:**
  - Uses `trash::delete` when `use_trash == true` (reporting error explicitly if Trash fails, never silently permanently deleting), else `fs::remove_file`, followed by empty parent directory pruning.
- **Circuit Breaker:**
  - Inspects OS error codes (`ENODEV`, `EIO`, `EROFS`) and checks destination mount existence on failure; immediately aborts the remaining queue on fatal device loss or after 5 consecutive I/O errors, recording `aborted_reason`.
- **Final Flush Stage:**
  - Emits `SyncStage::Flushing` and flushes destination buffers (`syncfs` on the destination directory fd on Linux) before returning `SyncReport` with `failed_items` ready for **Retry Failed Files**.

---

### 3. Tauri IPC Layer (`src-tauri/src/`)

- **`commands.rs`**:
  - `AppState` holding `cancel_flag: Arc<AtomicBool>`, `is_busy: Arc<AtomicBool>`, and `last_scan_id: Mutex<Option<String>>`.
  - Commands executed via `tauri::async_runtime::spawn_blocking`:
    - `list_mounted_drives() -> Result<Vec<DriveInfo>, String>`
    - `get_disk_space(path: String) -> Result<DiskSpace, String>`
    - `scan_and_diff(request: ScanRequest, on_progress: Channel<ScanProgressEvent>) -> Result<ScanResult, String>`
    - `execute_sync(request: SyncRequest, on_progress: Channel<SyncProgressEvent>) -> Result<SyncReport, String>`
    - `cancel_operation() -> Result<(), String>`

---

### 4. Frontend UI (`src/`)

Clean, high-clarity English desktop utility in a dark slate theme engineered for large directory trees:
- **Status Colors:** Emerald (`New`), Amber (`Modified`), Slate (`Identical`), Rose (`Dest-Only`), Orange (`Warning / Compat Issue`).
- **Components & Modules:**
  1. `lib/storage.ts`: Persists last-used Source/Destination paths, preferred compare mode, and custom ignore patterns in `localStorage`.
  2. `PathSelectorBar`: Source & Destination folder pickers + clickable **Detected Drives & Android Devices** chips (assignable to either **Source** or **Destination**, with `External Drive` / `Android MTP` badge, `fs_type`, and free-space bar) + MTP tips banner when an Android MTP path is active.
  3. `ControlToolbar`: **Safe Copy / Mirror** toggle, **Fast / Size Only / BLAKE3** toggle, **Ignore Rules** popover, **Scan & Compare** button.
  4. `SummaryStrip`: 4 clickable filter pills (`New`, `Modified`, `Identical`, `Dest-Only`), filesystem/scan warning indicator drawer, search input, bulk selection controls.
  5. `DiffTreeView`: Flattened expandable tree built from entries (`lib/tree.ts`) rendered via **`@tanstack/react-virtual`** so trees with 100,000+ files scroll smoothly at 60 FPS in WebKitGTK; includes tri-state checkboxes, status badges, size/date diff columns, and compatibility warning tooltips.
  6. `SyncFooterBar`: Selected file count & required bytes (including atomic headroom) vs destination free-space bar + **Start Backup** CTA.
  7. `MirrorConfirmModal` & `ProgressModal`: Deletion confirmation with Trash toggle; live progress bar with stage indicator (`Deleting` / `Copying` / `Flushing drive cache...`), speed (`MB/s`), ETA, Cancel button, and post-sync Summary Report featuring **Retry Failed Files** (when partial errors occur) and **Re-scan**.

---

## Verification Plan

### Automated Tests
1. **Rust Core Unit & Integration Tests:**
   ```bash
   cd /home/abusyafii/Projects/BroSync && cargo test -p brosync-core
   ```
   Covers:
   - Ignore rules including `.brosync.*.tmp` and `_BroSync_Archive` matching
   - `/proc/mounts` parser with `\040` escaped drive names
   - Special file handling (symlinks skipped, FIFO/named pipes skipped without hanging)
   - Diff status classification & 2-second FAT32/exFAT tolerance
   - Lazy two-phase BLAKE3 (confirming `New` and size-mismatched files are not hashed)
   - Filesystem compatibility checks (FAT32 `>= 4 GiB`, illegal chars, case collisions)
   - Atomic copy + `.tmp` cleanup on cancel + atomic free-space headroom calculation
   - Safe Copy, Mirror deletion (Trash vs permanent), selective action sync, canonical nested-directory & protected-root guardrails
   - Stale-diff protection (file disappearing between Scan and Execute is never mistakenly deleted)
   - Drive-disconnect circuit breaker abort after consecutive I/O errors
2. **Frontend Typecheck & Production Build:**
   ```bash
   cd /home/abusyafii/Projects/BroSync && npx tsc --noEmit && npm run build
   ```
3. **Full Tauri Linux Binary Check:**
   ```bash
   cd /home/abusyafii/Projects/BroSync && npm run tauri build -- --no-bundle
   ```

### Manual Verification
1. Run `npm run tauri dev` on Linux.
2. Verify external drives under `/media` or `/run/media` (including drives with spaces in their label) appear as quick-select chips with accurate `fs_type` and free space.
3. Test with sample folders containing `New`, `Modified`, `Identical`, `Dest-Only`, ignored (`node_modules`), and large file lists (10,000+ entries) to verify virtualized tree responsiveness.
4. Execute **Safe Copy** with selective checkboxes → verify progress bar, `Flushing drive cache...` phase, summary report, and re-scan accuracy.
5. Switch to **Mirror**, verify confirmation modal, Trash recovery of deleted `Dest-Only` files, and Retry Failed Files behavior on an intentionally unwritable target file.
