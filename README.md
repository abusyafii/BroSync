<p align="center">
  <img src="src-tauri/icons/icon.svg" alt="BroSync Logo" width="84" height="84" />
</p>

<h1 align="center">BroSync</h1>

<p align="center">
  A lightweight, fast, and transparent desktop backup utility for one-way file synchronization across your computer, external drives (HDD/SSD/USB), and Android phones via USB (MTP).
</p>

<p align="center">
  <img alt="Tauri v2" src="https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.86%2B-F74C00?style=flat-square&logo=rust&logoColor=white" />
  <img alt="React + TypeScript" src="https://img.shields.io/badge/React%2019-TypeScript-61DAFB?style=flat-square&logo=react&logoColor=black" />
  <img alt="Platform Linux" src="https://img.shields.io/badge/Platform-Linux%20(Ubuntu%2022.04%2B)-E95420?style=flat-square&logo=ubuntu&logoColor=white" />
</p>

---

Before copying or deleting a single byte, **BroSync** compares **Source** and **Destination** and presents a virtualized visual diff tree showing every **New**, **Modified**, **Identical**, and **Destination-Only** file—so you always stay in control of your backups.

## Features (Phase 1 — MVP)

### Visual Diff & Modern Desktop UI
- **Obsidian & Silver Dark UI:** High-contrast monochrome desktop interface designed for clarity so diff status badges (**New**, **Modified**, **Identical**, **Dest-Only**) stand out immediately.
- **Virtualized Diff Tree (`@tanstack/react-virtual`):** Smoothly browse, filter, search, and selectively check/uncheck folders and files (with tri-state checkboxes) even across tens of thousands of files.
- **Bottom Splitview Device Dock:** Quick-assign detected external USB drives and Android MTP devices to either **Source** or **Destination** (including direct streaming `Android -> External HDD/SSD` using only a 256 KB RAM buffer).
- **Dedicated Settings Menu & Live Status Bar:** Configure comparison method, default sync mode, Linux Trash guardrails, and custom glob ignore rules in one place.

### Safety-First Core Engine (`brosync-core`)
- **One-Way Backup by Design:** Predictable `Source -> Destination` backup in **Safe Copy** (never deletes) or **Mirror** (removes selected `Destination-Only` orphans) mode—no silent two-way merge conflicts.
- **Three Comparison Modes:**
  - **Fast (Metadata):** File size + modification time with **2-second tolerance** for FAT32/exFAT drives.
  - **Size Only (MTP):** Byte-size comparison ideal for Android USB (MTP) media backups with shifted timestamps.
  - **Deep (Lazy BLAKE3):** Byte-level cryptographic verification computed lazily only when files exist on both sides with matching sizes.
- **Atomic Copy + OS Buffer Flush:** Copies sequentially into `.brosync.<filename>.tmp`, flushes with `sync_data()`, preserves original `mtime`, atomically renames, and runs a final `syncfs` drive-cache flush before reporting *Safe to Disconnect*.
- **Stale-Diff (TOCTOU) Protection:** Sync actions carry expected source metadata; files disappearing from Source between Scan and Execute are never misclassified as deletions in Mirror mode.
- **Drive-Disconnect Circuit Breaker:** Immediately aborts the sync on fatal device errors (`ENODEV`, `EIO`, `EROFS`), missing destination mount, or 5 consecutive I/O failures.
- **External Filesystem Pre-Flight Checks:** Detects FAT32 `>= 4 GiB` file limits, Windows/FAT illegal characters (`: * ? " < > |`), and case-insensitive collisions on FAT32/exFAT/NTFS destinations.
- **Mirror Guardrails & Linux Trash:** Confirmation modal with exact deletion count/size, protected root checks (`/` and `$HOME`), and Linux Trash by default (never silently falling back to permanent deletion if Trash fails).
- **Android MTP (GVFS) Auto-Detection:** Automatically surfaces USB-connected Android phones mounted under `/run/user/$UID/gvfs/mtp:*` with MTP-safe guidance—zero companion app or ADB required.
- **One-Click Retry Failed Files:** Re-run only failed items from the post-sync summary without re-scanning.

---

## Architecture

BroSync is structured as a Cargo workspace with the pure Rust sync engine cleanly decoupled from the Tauri desktop shell:

```text
BroSync/
├── Cargo.toml                 # Cargo workspace (resolver = "3", MSRV 1.86)
├── crates/
│   └── brosync-core/          # Pure Rust engine (zero Tauri dependencies)
│       └── src/
│           ├── models.rs      # Domain types & serde IPC models
│           ├── ignore.rs      # globset built-in + custom ignore matcher
│           ├── drives.rs      # /proc/mounts octal decoder, statvfs, Android GVFS MTP
│           ├── scanner.rs     # Metadata-only walkdir (skips symlinks/FIFOs/sockets)
│           ├── differ.rs      # Smart diff, lazy BLAKE3, FAT32/exFAT/NTFS checks
│           └── executor.rs    # Atomic copy, syncfs flush, circuit breaker, Trash
├── src-tauri/                 # Tauri v2 desktop bridge & IPC commands
├── src/                       # React 19 + TypeScript + Tailwind CSS v4 frontend
└── docs/
    ├── PLAN_MVP.md            # Phase 1 architecture & verification blueprint
    └── ROADMAP_NEXT_PHASES.md # Phases 2–4 roadmap & technical design
```

---

## Getting Started (Ubuntu 22.04+)

### 1. Prerequisites
Install Node.js (v20+), Rust (`1.86+`), and native WebKitGTK / GTK3 development headers:

```bash
sudo apt update && sudo apt install -y \
  libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

### 2. Install Dependencies & Run in Development
```bash
npm install
npm run tauri dev
```

### 3. Run Tests & Production Build
```bash
# Run Rust core unit & integration tests (17 tests)
cargo test -p brosync-core

# Typecheck and build frontend
npx tsc --noEmit && npm run build

# Build optimized Linux desktop binary (without packaging bundle)
npx tauri build --no-bundle
```

### 4. Local Linux Installation (No `sudo` Required)
After building the release binary (`target/release/brosync`):

```bash
mkdir -p ~/.local/bin ~/.local/share/icons/hicolor/128x128/apps ~/.local/share/applications
cp target/release/brosync ~/.local/bin/brosync
chmod +x ~/.local/bin/brosync
cp src-tauri/icons/icon.png ~/.local/share/icons/hicolor/128x128/apps/brosync.png
```

---

## Roadmap

- **Phase 1 (MVP — Done):** Virtualized Smart Diff tree, Fast/Size-Only/Lazy-BLAKE3 comparison, Safe Copy & Mirror modes, Linux USB drive + Android MTP (GVFS) detection, FS compatibility checks, atomic copy + `syncfs`, disconnect circuit breaker, Trash guardrail, Settings menu, and Retry Failed Files.
- **Phase 2 (Next):** Saved backup profiles, USB drive UUID auto-detection + hotplug notifications, chunk-verified resumable large-file transfers, sync history & rolling logs.
- **Phase 3:** `_BroSync_Archive` file versioning, Move/Rename detection (with 1-to-many & same-FS safety), SQLite Offline Drive Catalog (FTS5 full-text search across unplugged drives).
- **Phase 4:** Companion CLI (`brosync-cli`), I/O bandwidth throttling + SSD adaptive concurrency, optional zero-knowledge folder encryption, Windows & macOS releases.

See [docs/PLAN_MVP.md](docs/PLAN_MVP.md) and [docs/ROADMAP_NEXT_PHASES.md](docs/ROADMAP_NEXT_PHASES.md) for full technical designs.
