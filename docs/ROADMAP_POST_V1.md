# BroSync — Post-v1.0 Feature Roadmap & Technical Plan (v1.1 – v1.3)

This document captures the structured feature roadmap and technical design plan for **BroSync** following the completion of v1.0.0 (Phases 1–4 in [PLAN_MVP.md](PLAN_MVP.md) and [ROADMAP_NEXT_PHASES.md](ROADMAP_NEXT_PHASES.md)).

> [!NOTE]
> **Core Philosophy Preserved:** BroSync remains a fast, transparent, deterministic **one-way backup utility** (`Source -> Destination`) built around a preview-first visual diff tree. All planned features reinforce external-drive reliability, background ergonomics, data integrity, and cross-platform parity without introducing opaque two-way merge complexity.

---

## Release Overview

| Release | Theme | Target Features |
| :--- | :--- | :--- |
| **v1.1.0** | Daily Physical-Drive Workflow & Background Ergonomics | System Tray + Autostart, Safe Eject/Unmount, Sleep Inhibitor, Pause/Resume Transfers |
| **v1.2.0** | Power UX, Diff Tree & Multi-Profile Productivity | Edit Profile + Batch Profile Queue, Diff Tree Context Menu & Sorting, Ignore Presets + `.brosyncignore`, Drag-and-Drop + Keyboard Shortcuts |
| **v1.3.0** | Cross-Platform Parity, Cold-Storage Integrity & Security | Windows/macOS Native Drive & Notification Parity, Bit-Rot Integrity Audit (Scrub), Vault Passphrase Hardening & Keyring, GVFS Network Shares (SMB/SFTP/NAS), Power-User Engine & CLI JSON |

---

## v1.1.0 — Daily Physical-Drive Workflow & Background Ergonomics

**Goal:** Eliminate day-to-day friction during real physical external HDD/SSD and Android MTP backup sessions, and make hotplug/scheduled alerts genuinely always-on.

### 1.1 System Tray Mode & Launch on Login
- **Problem:** Currently `src-tauri/Cargo.toml` does not enable Tauri's `tray-icon` feature, so closing the window terminates `watcher.rs` and stops USB hotplug monitoring and scheduled backup reminders.
- **Scope & Design:**
  - Enable `tray-icon` feature in `src-tauri/Cargo.toml` and register a tray menu (`Show BroSync`, `Connected Drives / Ready Profiles`, `Quit`).
  - Add **Close to System Tray** and **Launch BroSync on Login** toggles in `SettingsModal.tsx` (using `tauri-plugin-autostart` or XDG `~/.config/autostart/brosync.desktop` on Linux).
  - Reflect active sync status on the tray tooltip/icon while running in the background.
- **Primary Files:** `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src-tauri/src/watcher.rs`, `src/components/SettingsModal.tsx`.

### 1.2 Safe Eject / Unmount External Drives
- **Problem:** `ProgressModal.tsx` displays *"Backup Complete — Safe to Disconnect"* after `syncfs`, but users must still switch to their OS file manager to unmount and power off external USB drives safely.
- **Scope & Design:**
  - Add a `safe_eject_drive(mount_point: String)` backend command in `brosync-core/src/drives.rs` and `src-tauri/src/commands.rs`:
    - **Linux:** Flush buffers (`syncfs`), unmount partition via `udisksctl unmount -b <device>`, and safely power off USB enclosure via `udisksctl power-off -b <parent_device>` (only when no other partitions on that physical disk remain mounted).
    - **macOS:** Execute `diskutil eject <mount_point>`.
    - **Windows:** Invoke volume eject via Windows Storage API / `CM_Request_Device_EjectW`.
  - Expose a **Safely Eject Drive** button directly inside `ProgressModal.tsx` (when the destination is an external drive and sync succeeded) and an eject icon button on each external drive chip in `PathSelectorBar.tsx`.
- **Primary Files:** `crates/brosync-core/src/drives.rs`, `src-tauri/src/commands.rs`, `src/components/ProgressModal.tsx`, `src/components/PathSelectorBar.tsx`.

### 1.3 Prevent System Sleep (Inhibitor) During Active Operations
- **Problem:** Multi-hour backups (100 GB+ external HDD or Android MTP transfers) can be interrupted if the OS enters idle suspend/sleep mid-transfer.
- **Scope & Design:**
  - Acquire a system idle-sleep lock automatically when `scan_and_diff` or `execute_sync` starts, and release it deterministically via RAII guard on completion, cancellation, or error.
  - **Linux:** Hold a `systemd-inhibit --what=sleep:idle --who=BroSync --why="Backup in progress"` lock or D-Bus `org.freedesktop.ScreenSaver` / `org.freedesktop.login1.Manager.Inhibit`.
  - **Cross-platform option:** Integrate lightweight `keepawake` crate wrapped in a small `InhibitorGuard`.
  - Optional toggle in `SettingsModal.tsx` (enabled by default).
- **Primary Files:** `src-tauri/src/commands.rs`, `crates/brosync-cli/src/main.rs`, `src/components/SettingsModal.tsx`.

### 1.4 Pause & Resume Active Transfers
- **Problem:** `ProgressModal.tsx` currently only offers **Cancel Backup**. Users needing temporary disk/USB bandwidth during a large backup have to abort and restart.
- **Scope & Design:**
  - Add a shared `pause_flag: Arc<(Mutex<bool>, Condvar)>` to `AppState` and thread it into `executor.rs`'s streaming copy loop and worker pool.
  - Add `pause_operation` / `resume_operation` Tauri commands and a **Pause / Resume** button in `ProgressModal.tsx`.
  - Pause ETA & throughput smoothing cleanly while paused so speed metrics do not collapse to `0 B/s` upon resume.
- **Primary Files:** `crates/brosync-core/src/executor.rs`, `src-tauri/src/commands.rs`, `src/lib/tauri.ts`, `src/components/ProgressModal.tsx`.

---

## v1.2.0 — Power UX, Diff Tree & Multi-Profile Productivity

**Goal:** Make inspecting diffs, managing multiple profiles on the same external drive, and tuning ignore rules fast and effortless.

### 2.1 In-Place Profile Editing & Multi-Profile Batch Queue
- **Problem:** `ProfilesModal.tsx` only allows creating, loading, or deleting profiles—editing requires recreating a profile. Additionally, users with multiple profiles pointing to the same external HDD (e.g., *Photos*, *Documents*, *Projects*) must run each profile one by one.
- **Scope & Design:**
  - Add an **Edit** action on each saved profile card in `ProfilesModal.tsx` (update name, paths, mode, compare method, ignore rules, verify/archive flags, throttling, and schedule without losing `id` or `last_synced_at`).
  - Add a **Batch Queue ("Sync All Ready Profiles")** mode that scans and runs all selected online profiles sequentially, displaying an aggregate queue progress summary and individual run reports in History.
  - Mirror batch execution in CLI via `brosync-cli run --all-online` or `--profiles "Photos,Documents"`.
- **Primary Files:** `crates/brosync-core/src/profiles.rs`, `crates/brosync-cli/src/main.rs`, `src/components/ProfilesModal.tsx`, `src/App.tsx`.

### 2.2 Diff Tree Context Menu, Quick Preview & Column Sorting
- **Problem:** Rows in `DiffTreeView.tsx` currently support only checkbox selection and folder expansion.
- **Scope & Design:**
  - **Context Menu (Right-Click / Row Action Menu):**
    - *Add to Ignore Rules* (ignore exact path, folder, or extension `*.ext`, and immediately re-filter or re-scan).
    - *Open Source in File Manager* / *Open Destination in File Manager* (using `xdg-open` / OS reveal command).
    - *Copy Relative Path*.
  - **Quick Preview for `Modified` Files:**
    - Lightweight preview modal comparing Source vs. Destination metadata, side-by-side text diff for small UTF-8 text/config files (`<= 1 MiB`), or side-by-side image thumbnail preview before overwriting.
  - **Column Sorting & Size Filtering:**
    - Clickable column headers in `DiffTreeView.tsx` to sort folders/files by **Name**, **Source Size (largest first)**, **Status**, or **Modified Date**, plus an optional minimum size filter (e.g., `> 100 MB`) to quickly catch unwanted large files before backup.
- **Primary Files:** `src/components/DiffTreeView.tsx`, `src/lib/tree.ts`, `src/components/SummaryStrip.tsx`, `src-tauri/src/commands.rs`.

### 2.3 Ignore Rule Presets & `.brosyncignore` / `.gitignore` Support
- **Problem:** Users currently type custom ignore glob patterns manually in `SettingsModal.tsx`.
- **Scope & Design:**
  - Add one-click **Ignore Presets** in `SettingsModal.tsx` and profile editor:
    - *Developer / Build Artifacts:* `target/`, `dist/`, `build/`, `.next/`, `.nuxt/`, `.venv/`, `__pycache__/`, `*.pyc`, `.cache/`
    - *OS & Editor Junk:* `*.swp`, `*~`, `desktop.ini`, `.Spotlight-V100`, `.fseventsd`
    - *Temp & Media Cache:* `*.tmp`, `*.bak`, `Cache/`, `Thumbnails/`
  - Add opt-in toggles in `ignore.rs` / `scanner.rs` to automatically honor `.brosyncignore` (and optionally `.gitignore`) files inside scanned directories.
- **Primary Files:** `crates/brosync-core/src/ignore.rs`, `crates/brosync-core/src/scanner.rs`, `src/components/SettingsModal.tsx`.

### 2.4 Drag-and-Drop Folders & Keyboard Shortcuts
- **Problem:** Selecting folders requires opening the OS dialog or typing paths manually, and frequent actions have no keyboard shortcuts.
- **Scope & Design:**
  - Support Tauri v2 native file drag-and-drop (`onDragDropEvent`) onto the Source and Destination drop zones in `PathSelectorBar.tsx`.
  - Add global keyboard shortcuts in `App.tsx`:
    - `Ctrl+R` / `F5` — Scan & Compare
    - `Ctrl+Enter` — Start Backup
    - `Ctrl+F` — Focus Diff Tree search filter
    - `Ctrl+,` — Open Settings
    - `Esc` — Close active modal
- **Primary Files:** `src/components/PathSelectorBar.tsx`, `src/App.tsx`.

---

## v1.3.0 — Cross-Platform Parity, Cold-Storage Integrity & Security

**Goal:** Deliver true first-class Windows & macOS support matching the CI release targets, add archival bit-rot auditing, strengthen encryption ergonomics, and support mounted network targets.

### 3.1 Cross-Platform Drive Detection & Native Notifications (Windows & macOS)
- **Problem:** `.github/workflows/ci-release.yml` already builds Windows and macOS bundles, but `crates/brosync-core/src/drives.rs` currently relies on Linux `/proc/mounts` and `/sys/block`, `get_disk_space` returns `0` on non-Unix, and `src-tauri/src/watcher.rs` calls Linux `notify-send`.
- **Scope & Design:**
  - **Windows (`#[cfg(target_os = "windows")]`):**
    - Enumerate removable/fixed external drives via `GetLogicalDrives`, `GetDriveTypeW`, `GetVolumeInformationW` (label, filesystem type, stable volume serial/GUID), `GetDiskFreeSpaceExW`, and rotational detection via `DeviceIoControl` (`IOCTL_STORAGE_QUERY_PROPERTY`).
    - Handle Windows long paths (`\\?\`) transparently.
  - **macOS (`#[cfg(target_os = "macos")]`):**
    - Discover external mounts under `/Volumes` with `diskutil info -plist` (or DiskArbitration framework) for stable Volume UUID, filesystem type, removable flag, and SSD/HDD media type.
  - **Cross-Platform Notifications:**
    - Replace `notify-send` subprocess calls with `tauri-plugin-notification` across Linux, macOS, and Windows.
- **Primary Files:** `crates/brosync-core/src/drives.rs`, `src-tauri/src/watcher.rs`, `src-tauri/Cargo.toml`, `src-tauri/capabilities/default.json`.

### 3.2 Cold-Storage Integrity Audit (Bit-Rot Detection / Drive Scrub)
- **Problem:** External HDDs and flash drives stored offline for months can experience silent bit-rot or bad sectors without any change to file size or `mtime`.
- **Scope & Design:**
  - Persist computed BLAKE3 digests in SQLite `catalog_entries.blake3_hash` (column already exists in `catalog.rs` schema) during verified backups or explicit hash-indexing.
  - Add a **Verify / Scrub Drive** workflow in `CatalogModal.tsx` and `brosync-cli verify <mount_point>`:
    - Streams through indexed files on a connected drive, recomputes BLAKE3 checksums, and compares them against recorded hashes.
    - Reports `Verified OK`, `Corrupted (Hash Mismatch)`, `Modified (Metadata Changed)`, and `Missing` files, with exportable audit report.
- **Primary Files:** `crates/brosync-core/src/catalog.rs`, `crates/brosync-cli/src/main.rs`, `src-tauri/src/commands.rs`, `src/components/CatalogModal.tsx`.

### 3.3 Vault Passphrase Hardening & Keyring Integration
- **Problem:** `brosync-cli run --encrypt-passphrase <secret>` exposes secrets in shell history and process lists (`ps`). In the GUI, users must re-type passphrases every session with no pre-flight validation against an existing encrypted vault.
- **Scope & Design:**
  - **CLI Security:** Add `--passphrase-env <VAR>`, `--passphrase-file <PATH>`, and interactive no-echo TTY prompt (`rpassword`), deprecating raw `--encrypt-passphrase` with a warning.
  - **Vault Passphrase Verification:** Store a lightweight encrypted verification canary (`.brosync.vault.check`) or validate against an existing `.brosync.enc` header/chunk before syncing so a typo in the passphrase cannot mix two different keys inside the same vault folder.
  - **Optional OS Keyring Integration:** Allow opt-in per-profile passphrase storage via OS Secret Service (GNOME Keyring / KWallet / macOS Keychain / Windows Credential Manager) using the `keyring` crate.
- **Primary Files:** `crates/brosync-core/src/crypto.rs`, `crates/brosync-cli/src/main.rs`, `src/components/SettingsModal.tsx`, `src/components/ProfilesModal.tsx`.

### 3.4 Mounted Network Shares (SMB / SFTP / NAS via GVFS)
- **Problem:** Many users back up to a home NAS or local server mounted via SMB/SFTP/NFS, which on Linux desktop environments already mounts under `/run/user/$UID/gvfs/` (`smb-share:*`, `sftp:*`, `dav:*`) or `/mnt`.
- **Scope & Design:**
  - Extend `DeviceKind` with `NetworkShare` and detect GVFS `smb-share:*` / `sftp:*` mounts and `cifs`/`nfs`/`sshfs` entries in `drives.rs`.
  - Surface them as selectable **Network / NAS** device chips in `PathSelectorBar.tsx` with network-friendly defaults (skip `syncfs` where unsupported, tolerate transient network retries).
- **Primary Files:** `crates/brosync-core/src/models.rs`, `crates/brosync-core/src/drives.rs`, `src/components/PathSelectorBar.tsx`.

### 3.5 Power-User Engine & CLI Enhancements
- **Optional Auto-Run Scheduled Safe Copy:** Upgrade the periodic schedule check in `watcher.rs` so profiles can choose between *Remind Only* (current default) or *Auto-Run Safe Copy in Background* when the drive is online (restricted to `SafeCopy` mode for safety).
- **Empty-Directory Sync & Symlink Policy:** Add opt-in toggles for preserving empty directories and choosing symlink behavior (*Skip* [default], *Follow target file*, or *Preserve symlink* on POSIX destinations).
- **Structured CLI Output & Profile Management:** Add `--json` output flag to `brosync-cli diff`, `run`, `drives`, and `search`, plus a `brosync-cli profiles` subcommand for headless automation scripts.
- **Pre/Post-Backup Hooks (Optional):** Allow configuring shell commands to run before or after a profile sync (e.g., triggering custom notifications or snapshots).
- **Primary Files:** `crates/brosync-core/src/scanner.rs`, `crates/brosync-core/src/executor.rs`, `crates/brosync-cli/src/main.rs`, `src-tauri/src/watcher.rs`.

---

## Architecture Impact Matrix

| Feature Area | `brosync-core` | `brosync-cli` | `src-tauri` | `src/` (React UI) |
| :--- | :---: | :---: | :---: | :---: |
| System Tray & Autostart | — | — | Yes | Settings |
| Safe Eject / Unmount | `drives.rs` | `drives` | `commands.rs` | Progress & PathBar |
| Sleep Inhibitor | — | `main.rs` | `commands.rs` | Settings |
| Pause / Resume Sync | `executor.rs` | — | `commands.rs` | ProgressModal |
| Edit Profile & Batch Queue | `profiles.rs` | `main.rs` | `commands.rs` | ProfilesModal, App |
| Diff Tree Context Menu & Sort | — | — | `commands.rs` | DiffTreeView, Tree |
| Ignore Presets & `.brosyncignore` | `ignore.rs`, `scanner.rs` | `main.rs` | — | SettingsModal |
| Cross-Platform Drives & Notif | `drives.rs` | — | `watcher.rs` | — |
| Bit-Rot Integrity Audit (Scrub) | `catalog.rs` | `main.rs` | `commands.rs` | CatalogModal |
| Passphrase Hardening & Keyring | `crypto.rs` | `main.rs` | `commands.rs` | Settings, Profiles |
| GVFS Network Shares (SMB/NAS) | `drives.rs`, `models.rs` | `main.rs` | — | PathSelectorBar |

---

## Verification Expectations (Per Milestone)

Every feature implemented from this roadmap must maintain BroSync's quality bar:
1. Unit and integration tests in `cargo test -p brosync-core` covering new engine behaviors and edge cases.
2. Clean frontend type-check and bundle via `npx tsc --noEmit && npm run build`.
3. Passing CLI build (`cargo build -p brosync-cli --release`) and Tauri desktop build (`npx tauri build --no-bundle`).
4. Zero regressions to core safety invariants (atomic copy, stale-diff protection, Mirror guardrails, circuit breaker).
