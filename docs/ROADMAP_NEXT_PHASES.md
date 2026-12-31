# BroSync — Next Phases Roadmap & Technical Design (Phases 2–4)

This document details the architecture and feature blueprints for **BroSync** after Phase 1 (MVP) is complete. Every phase builds incrementally on the decoupled Rust core engine designed in [PLAN_MVP.md](PLAN_MVP.md).

> [!NOTE]
> **Design Boundary (One-Way Backup Focus):** Across all phases, BroSync remains a deterministic **one-way backup utility** (`Source -> Destination`) supporting computers, external drives, and Android USB (MTP via GVFS). True bidirectional (two-way) sync with automated conflict resolution and custom ADB/mobile companion protocols are intentionally out of scope so backups remain simple, transparent, and predictable.

---

## High-Level Evolution Architecture

```mermaid
flowchart TB
    subgraph Workspace["Cargo Workspace (Phase 4 Target)"]
        Core["crates/brosync-core\n(Scanner, Differ, Executor, Ignore,\nVersioning, RenameDetector, Crypto)"]
        Catalog["crates/brosync-catalog\n(SQLite Profiles, History, Offline Index)"]
        CLI["crates/brosync-cli\n(Headless CLI & Cron Automation)"]
        GUI["src-tauri\n(Tauri v2 Desktop App + Tray + Notifications)"]
    end

    GUI --> Core
    GUI --> Catalog
    CLI --> Core
    CLI --> Catalog
    Catalog --> DB[("~/.local/share/brosync/brosync.db\n(SQLite + FTS5)")]
```

---

## Phase 2 — Backup Profiles, External Drive Auto-Detection & Resume

**Goal:** Turn BroSync from a one-off manual diff tool into an effortless *"plug in your drive and click Sync"* daily backup companion.

### 2.1 Saved Backup Profiles
Instead of re-selecting Source, Destination, Mode, and Ignore Rules every time, users save named profiles (e.g., *"Work Projects → WD Passport 2TB"*).

- **Storage:** SQLite table `profiles` (or JSON config in `~/.config/brosync/profiles.json` migrated to SQLite in Phase 3).
- **Key Fields:**
  ```rust
  pub struct BackupProfile {
      pub id: String,
      pub name: String,
      pub source_path: String,
      pub target_drive_uuid: Option<String>,     // Stable partition UUID (survives mount path changes)
      pub target_drive_label: Option<String>,    // Human-readable fallback label
      pub target_relative_dir: String,           // e.g. "Backups/WorkProjects"
      pub sync_mode: SyncMode,
      pub compare_method: CompareMethod,
      pub ignore_patterns: Vec<String>,
      pub use_trash: bool,
      pub verify_after_copy: bool,
      pub auto_prompt_on_connect: bool,
      pub last_synced_at: Option<i64>,
  }
  ```
- **Smart Destination Resolution:** When a drive with matching `target_drive_uuid` is mounted at `/media/user/WD_2TB` (or `/run/media/user/WD_2TB_1`), BroSync dynamically resolves `<current_mount_point>/<target_relative_dir>`.

### 2.2 External Drive UUID Detection & Hotplug Notifications (Linux)
- **Drive Identification:**
  - Read stable partition UUIDs via `/dev/disk/by-uuid` (symlink resolution to block device) and device serial via `/sys/block/<dev>/device/serial`.
  - Match mounted paths from `/proc/mounts` (with octal escape decoding) against device nodes to enrich `DriveInfo` with `uuid` and `serial`.
- **Hotplug Watcher:**
  - Background Rust task listening to Linux mount/udev events (via `udev` crate or `epoll` with `POLLPRI` on `/proc/mounts`—no root privileges required).
  - When a known profile's drive is plugged in:
    1. Run a lightweight background quick-scan (if `auto_prompt_on_connect` is enabled).
    2. Send a native Linux desktop notification (`tauri-plugin-notification`):
       *"Drive 'WD Passport' connected — 24 new files (1.4 GB) ready to back up."*
    3. Clicking the notification focuses BroSync directly on that profile's diff preview.
- **System Tray Mode:** Optional minimize-to-tray using Tauri v2 `tray-icon` feature so BroSync stays quiet in the background until a backup drive is connected.

### 2.3 Chunk-Verified Resumable Large-File Transfer & Post-Copy Verification
- **Chunked Resumable Copy:**
  - For large files (e.g., `>= 100 MiB` videos/archives/ISOs), write to `.brosync.<filename>.part` along with a small sidecar `.brosync.<filename>.resume.json` storing `{ sourceSize, sourceMtime, chunkSizeBytes, bytesWritten, chunkHashes: Vec<String> }` (e.g., BLAKE3 hash per 16 MiB chunk).
  - Using per-chunk hashes avoids trying to serialize opaque internal `blake3::Hasher` state across restarts: on resume after USB disconnect or cancel, BroSync verifies `sourceSize`/`sourceMtime` and checks the last written chunk's BLAKE3 digest in `.part`, then resumes cleanly from `bytesWritten` instead of restarting a 20 GB file from 0%.
- **Post-Copy Integrity Verification (`verify_after_copy`):**
  - Compute BLAKE3 hash of the source stream during copy; optionally re-read the destination file after `sync_data()` and compare hashes to detect faulty USB cables or failing flash drives.

### 2.4 Backup History, Diagnostics & Exportable Reports
- Persist every completed `SyncReport` with timestamp, profile ID, file counts, bytes transferred, duration, and detailed per-file action log.
- UI tab **History** showing past runs + export as `.json`, `.csv`, or `.txt`.
- **Rolling File Diagnostics:** Persist structured `tracing` logs to `~/.local/share/brosync/logs/` with rotation so I/O errors, mount changes, or permission issues are easy to inspect.

---

## Phase 3 — Versioning, Move/Rename Detection & Offline Drive Catalog

**Goal:** Add pro-grade data safety (never lose an overwritten version), save hours when reorganizing large folders, and let users search across multiple unplugged external drives.

### 3.1 Safe Versioning (`_BroSync_Archive` Before Overwrite / Delete)
- Add a toggleable option: **Archive Replaced/Deleted Files**.
- Before overwriting a `Modified` file or removing a `DestinationOnly` file:
  - Move the old destination file into `<destination>/_BroSync_Archive/<YYYY-MM-DD_HHMMSS>/<relative_path>`.
  - The `_BroSync_Archive` folder name is intentionally non-hidden so everyday users can easily browse and manually recover older versions in any file manager without enabling hidden files.
  - `_BroSync_Archive` is included in the built-in ignore list from Phase 1 so archives are never re-diffed as orphans.
- **Retention Policy (Configurable per Profile):**
  - Keep last `N` versions per file (e.g., `5`), OR
  - Keep versions for `X` days (e.g., `30 days`), OR
  - Cap archive size (e.g., max `10 GB`, pruning oldest snapshots first).
- **Restore UI:** Simple "Time Machine-style" version drawer in the app to restore any archived version back to Source or Destination.

### 3.2 Smart Move & Rename Detection
- **Problem:** Moving a 50 GB `Photos_2025/` folder into `Archive/Photos_2025/` normally appears as 50 GB `New` + 50 GB `DestinationOnly`, wasting time and SSD wear.
- **Algorithm (Two-Stage Fingerprinting with Safety Constraints):**
  1. Verify that old and new destination paths reside on the **same filesystem / device ID** (`st_dev`) so `fs::rename` will not fail with `EXDEV`.
  2. Only run on candidate pairs where a `New` file and a `DestinationOnly` file share the **exact same `file_size`** (`size > 0`).
  3. Compute a fast **Quick Fingerprint** (BLAKE3 of first 64 KB + middle 64 KB + last 64 KB) for matching size candidates; confirm with full BLAKE3 hash when collisions or high-confidence checks apply.
  4. **1-to-Many Handling:** If one `DestinationOnly` file matches multiple `New` files (the user moved and duplicated a file), pair **one** target as `DiffStatus::Moved { old_path, new_path }` (instant `fs::rename`) and keep the remaining copies as `New` (copied normally).
- **Execution:** Perform instant `fs::rename` on the external drive (milliseconds instead of copying 50 GB), displayed with a distinct **Cyan / Moved** badge in `DiffTreeView`.

### 3.3 Offline Drive Catalog (Search Unplugged Drives)
- **Use Case:** Users with 3–5 external hard drives want to know *"Which HDD has `Client_Final_Render.mov`?"* without plugging in every drive one by one.
- **SQLite Database (`~/.local/share/brosync/brosync.db`):**
  ```sql
  CREATE TABLE drives (
      uuid TEXT PRIMARY KEY,
      label TEXT NOT NULL,
      serial TEXT,
      fs_type TEXT,
      total_bytes INTEGER,
      last_free_bytes INTEGER,
      last_seen_at INTEGER NOT NULL
  );

  CREATE TABLE catalog_entries (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      drive_uuid TEXT NOT NULL REFERENCES drives(uuid) ON DELETE CASCADE,
      root_subpath TEXT NOT NULL,
      relative_path TEXT NOT NULL,
      file_name TEXT NOT NULL,
      size_bytes INTEGER NOT NULL,
      mtime INTEGER NOT NULL,
      blake3_hash TEXT,
      indexed_at INTEGER NOT NULL
  );

  -- Fast instant search across hundreds of thousands of offline files
  CREATE VIRTUAL TABLE catalog_fts USING fts5(
      file_name,
      relative_path,
      content='catalog_entries',
      content_rowid='id'
  );
  ```
- **UI Tab — "Drive Catalog":**
  - Lists all registered external drives with status (`Online` / `Offline`), last backup date, and capacity bar.
  - Global search bar querying `catalog_fts` in `< 20 ms`, showing matching files, sizes, and which physical drive holds them.
  - Bonus feature: **Cross-Drive Duplicate Finder** (find identical files duplicated across multiple external drives using size + hash).

---

## Phase 4 — Performance Controls, Security, CLI & Cross-Platform

**Goal:** Polish BroSync into a full cross-platform suite for both GUI users and power users/developers.

### 4.1 Cargo Workspace Refactor & Companion CLI (`brosync`)
Split the Rust backend into clean workspace crates:
- `crates/brosync-core`: Pure sync, diff, rename detection, versioning, and crypto engine.
- `crates/brosync-catalog`: SQLite profiles, history, and offline drive index.
- `crates/brosync-cli`: Headless binary powered by `clap` + `indicatif` progress bars:
  ```bash
  brosync drives                          # List mounted external drives
  brosync diff ~/Photos /media/WD/Photos  # Print colored diff summary
  brosync run --profile work-hdd          # Execute saved profile (cron/systemd friendly)
  brosync search "invoice_2026"           # Search offline drive catalog
  ```
- `src-tauri`: Thin GUI bridge calling `brosync-core` and `brosync-catalog`.

### 4.2 I/O Bandwidth Throttling, Adaptive Concurrency & Scheduling
- **Token-Bucket Rate Limiter** inside `executor.rs` copy loop (e.g., `Unlimited`, `50 MB/s`, `20 MB/s`, `10 MB/s`) so heavy backups do not slow down video editing or daily work.
- **Storage-Aware Concurrency:** Keep **sequential copy (1 worker)** as the default for rotational external HDDs (preventing seek thrashing via `/sys/block/<dev>/queue/rotational`), while allowing optional **light parallelism (2–4 workers)** for external SSD/NVMe drives to dramatically speed up thousands of small files.
- **Background Auto-Sync Rules:** Optional per-profile schedule (*"Sync automatically every 6 hours while drive is connected"*).

### 4.3 Optional Folder Encryption (Zero-Knowledge External Drive Vault)
- Per-profile opt-in encryption for sensitive folders (tax documents, IDs, private keys).
- Uses modern audited Rust cryptography (**ChaCha20-Poly1305** + **Argon2id** key derivation, or `age` format) so files on the external drive remain unreadable if the drive is lost or stolen.
- Filename encryption optional; encrypted vault includes a self-contained header so files can also be decrypted via `brosync-cli` on any OS.

### 4.4 Cross-Platform Support & Packaging
- **Linux (Phase 1+):** `.deb`, `.AppImage`, `.rpm`, and AUR/Flatpak metadata.
- **Windows:**
  - Drive detection via Windows API (`GetLogicalDrives`, `GetDriveTypeW`, `GetVolumeInformationW` for Volume Serial Number).
  - Long-path support (`\\?\` prefix for paths > 260 chars).
  - Installer: `.msi` & NSIS `.exe`.
- **macOS:**
  - Drive detection via `/Volumes` + DiskArbitration / `diskutil` UUID.
  - Signed `.dmg` universal binary (Apple Silicon + Intel).
- **CI/CD:** GitHub Actions matrix running `cargo test`, `tsc`, and Tauri bundle builds on every release tag, plus optional in-app updater (`tauri-plugin-updater`).

---

## Milestone Summary Table

| Phase | Core Focus | Key Deliverables |
| :--- | :--- | :--- |
| **Phase 1 (MVP)** | Visual Diff & Safe Sync (Linux) | Virtualized Diff Tree, Fast/Lazy-BLAKE3 compare, Safe Copy & Mirror, FS Compat checks, Atomic Copy + `fsync`, Circuit Breaker, Trash guardrail |
| **Phase 2** | Automation & Resilience | Saved Profiles, USB UUID Auto-Detect + Hotplug Notifications, Chunk-Verified Resumable Copy, Sync History & Rolling Logs |
| **Phase 3** | Pro Data Safety & Catalog | `_BroSync_Archive` Versioning, Move/Rename Detection (1-to-many & same-FS), SQLite Offline Drive Catalog (FTS5) |
| **Phase 4** | Ecosystem & Scale | `brosync-cli`, I/O Throttling & SSD Adaptive Concurrency, Optional Encryption, Windows & macOS Cross-Platform Releases |
