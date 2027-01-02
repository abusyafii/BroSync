<p align="center">
  <img src="src-tauri/icons/icon.png" alt="BroSync Logo" width="96" height="96" />
</p>

<h1 align="center">BroSync</h1>

<p align="center">
  <strong>Fast, diff-first desktop &amp; CLI backup utility for external drives and Android MTP.</strong><br />
  Preview every change before copying or deleting a single byte.
</p>

<p align="center">
  <img alt="Version 1.3.0" src="https://img.shields.io/badge/version-1.3.0-10B981?style=flat-square" />
  <img alt="License GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue?style=flat-square" />
  <img alt="Tauri v2" src="https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="Rust 1.86+" src="https://img.shields.io/badge/Rust-1.86%2B-F74C00?style=flat-square&logo=rust&logoColor=white" />
  <img alt="SQLite FTS5" src="https://img.shields.io/badge/SQLite-FTS5-003B57?style=flat-square&logo=sqlite&logoColor=white" />
</p>

<p align="center">
  <a href="#key-features">Features</a> &nbsp;·&nbsp;
  <a href="#installation">Installation</a> &nbsp;·&nbsp;
  <a href="#desktop-usage">Desktop Usage</a> &nbsp;·&nbsp;
  <a href="#companion-cli">CLI Reference</a> &nbsp;·&nbsp;
  <a href="#safety--storage-details">Safety Details</a>
</p>

---

**BroSync** is a transparent, one-way backup suite built with **Rust** and **Tauri v2**. Designed for computers, external HDDs/SSDs/USB drives, and USB-connected Android phones (MTP), BroSync scans Source and Destination first and renders a virtualized visual diff tree so you know exactly what is **New**, **Modified**, **Moved**, **Identical**, or **Destination-Only** before running a backup.

## Key Features

| Category | Capabilities |
| :--- | :--- |
| **Visual Smart Diff** | Virtualized folder tree (`@tanstack/react-virtual`) handling 100,000+ files smoothly, tri-state folder checkboxes, clickable column sorting, min-size filter, right-click context menu (Quick Diff / Image Preview, Open in File Manager, Add to Ignore), drag-and-drop folders, and keyboard shortcuts (`Ctrl+R`, `Ctrl+Enter`, `Ctrl+F`). |
| **Safe Copy & Mirror** | **Safe Copy** (green) copies new/updated files and never deletes orphans. **Mirror** (red) syncs deletions with an explicit confirmation modal, protected root checks, and **Linux Trash** by default. Supports optional empty-directory sync, symlink policies, and pre/post-sync shell hooks. |
| **External Drives, MTP & Network Shares** | Auto-detects mounted USB drives (Linux, macOS, Windows), Android phones via Linux GVFS MTP, and mounted Network/NAS shares (SMB/SFTP/NFS/WebDAV) with one-click **Safe Eject / Unmount**. Streams directly from **Android → External HDD/SSD** using a 256 KB RAM buffer (zero local disk staging). |
| **Smart Move & Rename Detection** | Two-stage BLAKE3 fingerprinting pairs reorganized folders/files on the same drive and performs instant `fs::rename` (shown with **Cyan `Moved`** badges) instead of re-copying gigabytes. |
| **Atomic, Pausable & Resumable Transfers** | Writes to `.brosync.<name>.tmp`, flushes with `sync_data()`, preserves original `mtime`, atomically renames, holds an OS sleep inhibitor (`systemd-inhibit`/`caffeinate`), supports **Pause / Resume** mid-transfer, and runs `syncfs` before reporting *Safe to Disconnect*. Large files (`>= 100 MiB`) support chunk-verified `.part` resume after disconnects. |
| **Post-Copy BLAKE3 & Bit-Rot Audit** | Optional read-back BLAKE3 integrity verification on copy plus a **Cold-Storage Bit-Rot Integrity Audit (Scrub)** in the Drive Catalog and `brosync-cli verify` to catch silent drive corruption months later. |
| **Safe Versioning (`BroSync Archive`)** | Optionally archives replaced/deleted files into `BroSync Archive/<timestamp>/` with retention policies (max versions, max days, max GB) and a built-in **Archive Restore** browser. |
| **Offline Drive Catalog (SQLite FTS5)** | Automatically indexes backed-up drives so you can search across all **unplugged external drives** in milliseconds and detect **Cross-Drive Duplicates**. |
| **Saved Profiles, Batch Queue & System Tray** | Create, edit, and batch-run all online profiles in sequence (`Sync All Online`), minimize to System Tray with launch-on-login autostart, receive hotplug alerts, and configure per-profile scheduled reminders or automatic background Safe Copy. |
| **Throttling, Ignore Presets & Concurrency** | Token-bucket bandwidth cap (`5`–`100 MB/s` or unlimited), storage-aware copy workers (`1` sequential for rotational HDDs, up to `3–4` parallel workers for SSDs), 1-click Ignore Presets, and `.brosyncignore` / `.gitignore` support. |
| **Zero-Knowledge Vault Encryption** | Optional per-chunk streaming **ChaCha20-Poly1305 + Argon2id** encryption (`*.brosync.enc`) with `.brosync.vault.check` passphrase canary verification, optional OS Keyring profile storage, and secure CLI passphrase input (`--passphrase-env`, `--passphrase-file`, `--passphrase-prompt`). |
| **History, Reports & CLI** | Full backup history with per-file logs, `.json` / `.csv` / `.txt` export, rotating diagnostic logs, and a standalone headless `brosync-cli` with `--json` output for scripts and `cron`. |

---

## Installation

### Prerequisites (Ubuntu 22.04+)
Install **Node.js (v20+)**, **Rust (`1.86+`)**, and native WebKitGTK / GTK3 development libraries:

```bash
sudo apt update && sudo apt install -y \
  libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

### Build from Source
```bash
git clone git@github.com:abusyafii/BroSync.git
cd BroSync

# Install frontend dependencies
npm install

# Build both the desktop GUI binary and companion CLI
cargo build -p brosync-cli --release
npx tauri build --no-bundle
```

### Install Locally on Linux (No `sudo` Required)
```bash
mkdir -p ~/.local/bin ~/.local/share/icons/hicolor/128x128/apps ~/.local/share/applications

cp target/release/brosync ~/.local/bin/brosync
cp target/release/brosync-cli ~/.local/bin/brosync-cli
chmod +x ~/.local/bin/brosync ~/.local/bin/brosync-cli
cp src-tauri/icons/icon.png ~/.local/share/icons/hicolor/128x128/apps/brosync.png
```

Create `~/.local/share/applications/brosync.desktop` so **BroSync** appears in your Ubuntu App Launcher:

```ini
[Desktop Entry]
Name=BroSync
GenericName=Smart Backup & Diff Utility
Comment=Diff-first backup utility for external drives and Android MTP
Exec=/home/YOUR_USER/.local/bin/brosync
Icon=/home/YOUR_USER/.local/share/icons/hicolor/128x128/apps/brosync.png
Terminal=false
Type=Application
Categories=Utility;System;FileTools;Archiving;
StartupWMClass=brosync
```

> Replace `YOUR_USER` with your Linux username.

---

## Desktop Usage

### 1. Basic Backup (`Computer -> External Drive` or `Drive -> Drive`)
1. Pick **Source (From)** and **Destination (Backup To)** in the bottom split panel—or click **`Src`** / **`Dst`** on any detected USB drive chip.
2. Choose **Safe Copy** (green, additive backup) or **Mirror** (red, removes selected `Destination-Only` orphans) in the top bar.
3. Click **Scan & Compare** to inspect the virtualized diff tree, filter by status pill, or uncheck specific folders/files.
4. Click **Start Backup**. BroSync shows live transfer speed, ETA, verification/archiving stages, and flushes OS buffers before displaying *Safe to Disconnect*.

### 2. Backing Up an Android Phone (USB MTP)
1. Connect your Android phone via USB, unlock the screen, and select **File Transfer (MTP)** on the phone.
2. Your phone appears automatically in the bottom **Devices** strip with an **MTP** badge—click **`Src`** to set it as Source (and set either a local folder or an external HDD/SSD as Destination).
3. Open **Settings (⚙️)** and select **Size Only (MTP)** as the comparison method to avoid false positives from MTP timestamp drift. Keep the phone unlocked during large transfers.

### 3. Profiles, Archive Restore & Offline Drive Catalog
- **Profiles (Bookmark icon):** Save your current Source, Destination, Mode, Ignore Rules, and Schedule. External drives are linked by partition UUID so reconnecting the drive automatically resolves the right path and triggers a notification.
- **Version Archive (Archive icon):** Browse `BroSync Archive` snapshots for the selected Destination and restore any prior file version back to **Destination** or **Source** in one click.
- **Offline Drive Catalog (Database icon):** Search files across all previously backed-up drives even when unplugged, re-index any connected drive, or inspect **Cross-Drive Duplicates**.
- **History (Clock icon):** Review past backup runs, inspect per-file outcomes, and export reports as **JSON**, **CSV**, or **TXT**.

### 4. Encrypted Backups (Zero-Knowledge Vault)
1. Open **Settings (⚙️)** → **Zero-Knowledge Vault Encryption** and enter a session passphrase (never saved to disk).
2. Run a backup as usual—files are encrypted on the fly as `*.brosync.enc` using **ChaCha20-Poly1305 + Argon2id**.
3. To recover plaintext files later, use **Settings → Decrypt Vault...** or `brosync-cli decrypt` on any machine.

---

## Companion CLI

`brosync-cli` shares the exact same Rust core engine, profiles, history, and SQLite catalog as the desktop app—ideal for terminal workflows, `cron`, or `systemd` timers.

| Command | Description |
| :--- | :--- |
| `brosync-cli drives [--json]` | List mounted USB drives (HDD/SSD type, FS, UUID, free space), Android MTP devices & network shares |
| `brosync-cli profiles [--json]` | List saved backup profiles and online/offline target drive status |
| `brosync-cli eject <mount_point>` | Safely flush, unmount, and power off an external drive |
| `brosync-cli diff <src> <dst> [--json]` | Print a colored (or JSON) diff summary without modifying any files |
| `brosync-cli run --profile <name>` | Run a saved backup profile (or `--all-online` / `--profiles a,b`) with live progress bar |
| `brosync-cli run --source <s> --dest <d>` | Run an ad-hoc backup with custom flags (`--passphrase-env`, `--eject-after`, `--empty-dirs`, `--symlinks`) |
| `brosync-cli search <query> [--json]` | Search the offline SQLite FTS5 drive catalog |
| `brosync-cli index <mount_point>` | Index a mounted drive into the offline catalog |
| `brosync-cli verify <mount_point> [--seed-hashes]` | Run a cold-storage BLAKE3 bit-rot integrity audit on an indexed drive |
| `brosync-cli decrypt <in> <out>` | Decrypt a `.brosync.enc` file or encrypted vault directory (`--passphrase-prompt` / `--passphrase-env`) |

### Common CLI Examples
```bash
# Inspect connected drives and UUIDs
brosync-cli drives

# Preview changes with Deep BLAKE3 comparison
brosync-cli diff ~/Photos /media/user/WD_2TB/Photos --compare blake3

# Run a saved profile with 50 MB/s bandwidth cap, BLAKE3 verify, and archiving
brosync-cli run --profile "Work Projects" --throttle 50 --verify --archive

# Run an encrypted ad-hoc backup using 3 parallel SSD workers
brosync-cli run --source ~/Documents/Taxes --dest /media/user/SSD/Vault \
  --workers 3 --encrypt-passphrase "your-passphrase"

# Search across unplugged external drives
brosync-cli search "Client_Final_Render"

# Decrypt an encrypted vault back to plaintext
brosync-cli decrypt /media/user/SSD/Vault ~/RestoredTaxes --passphrase "your-passphrase"
```

---

## Safety & Storage Details

### Comparison Modes
| Mode | How Files Are Compared | Best For |
| :--- | :--- | :--- |
| **Fast (Metadata)** | Byte size + `mtime` with **2-second tolerance** | Everyday external HDD/SSD backups (FAT32/exFAT/NTFS/ext4) |
| **Size Only (MTP)** | Byte size only | Android USB (MTP) photo/video backups with shifted timestamps |
| **Deep (BLAKE3)** | Size check first, then lazy streaming BLAKE3 hash | Archival integrity audits & silent-change detection |

### Built-in Safety Guardrails
- **Drive-Disconnect Circuit Breaker:** Aborts immediately on `ENODEV`/`EIO`/`EROFS`, missing destination mount, or 5 consecutive I/O errors.
- **Stale-Diff Protection:** Verifies source metadata before copying or deleting so files that vanish between Scan and Execute are never mistakenly deleted in Mirror mode.
- **External FS Compatibility Checks:** Automatically flags FAT32 files `>= 4 GiB`, illegal Windows/FAT characters (`: * ? " < > |`), and case-insensitive filename collisions before copying.
- **Default Ignore Rules:** `.git`, `node_modules`, `.DS_Store`, `Thumbs.db`, `.Trash-*`, `$RECYCLE.BIN`, `.brosync.*.tmp`, `.brosync.*.part`, `.brosync.*.resume.json`, `BroSync Archive`.

### Local Data Paths (Linux)
- **Saved Profiles:** `~/.config/brosync/profiles.json`
- **Offline Drive Catalog (SQLite FTS5):** `~/.local/share/brosync/brosync.db`
- **Backup History:** `~/.local/share/brosync/history.json`
- **Rolling Diagnostic Logs:** `~/.local/share/brosync/logs/brosync.log`

---

## Development & Testing
```bash
# Run all 42 Rust core unit & integration tests
cargo test -p brosync-core

# Typecheck and build the React + Tailwind frontend
npx tsc --noEmit && npm run build

# Launch desktop app with hot-reload
npm run tauri dev
```

---

## License

Released under the [GNU General Public License v3.0](LICENSE).
