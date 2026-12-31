<p align="center">
  <img src="src-tauri/icons/icon.svg" alt="BroSync Logo" width="84" height="84" />
</p>

<h1 align="center">BroSync</h1>

<p align="center">
  Fast, diff-first desktop &amp; CLI backup utility for external drives (HDD/SSD/USB) and Android MTP. Built with Tauri v2, Rust, BLAKE3 &amp; SQLite FTS5.
</p>

<p align="center">
  <img alt="Version" src="https://img.shields.io/badge/Version-1.0.0-10B981?style=flat-square" />
  <img alt="Tauri v2" src="https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.86%2B-F74C00?style=flat-square&logo=rust&logoColor=white" />
  <img alt="React + TypeScript" src="https://img.shields.io/badge/React%2019-TypeScript-61DAFB?style=flat-square&logo=react&logoColor=black" />
  <img alt="SQLite FTS5" src="https://img.shields.io/badge/SQLite-FTS5-003B57?style=flat-square&logo=sqlite&logoColor=white" />
  <img alt="Platform Linux" src="https://img.shields.io/badge/Platform-Linux%20%7C%20macOS%20%7C%20Windows-E95420?style=flat-square" />
</p>

---

Before copying or deleting a single byte, **BroSync** compares **Source** and **Destination** and presents a virtualized visual diff tree showing every **New**, **Modified**, **Moved**, **Identical**, and **Destination-Only** file—so you always stay in control of your backups.

## Features (`v1.0.0` — Phases 1–4 Complete)

### Phase 1 — Visual Diff & Safe Core Engine
- **Obsidian & Silver Desktop UI:** Monochrome dark interface with centered mode controls (green **Safe Copy** / red **Mirror**), virtualized diff tree (`@tanstack/react-virtual`), bottom Source ↔ Destination split dock, live footer status bar, and Settings modal.
- **Three Comparison Modes:** **Fast (Metadata)** with 2-second FAT32/exFAT tolerance, **Size Only (MTP)** for Android USB timestamp quirks, and **Deep (Lazy BLAKE3)** computed only when file sizes match.
- **Safety-First Execution:** Atomic copy + `sync_data()`/`syncfs` drive buffer flush, stale-diff protection, drive-disconnect circuit breaker, FAT32/exFAT/NTFS pre-flight compatibility checks, Linux Trash guardrail, Android MTP (GVFS) detection, and one-click **Retry Failed Files**.

### Phase 2 — Profiles, Hotplug & Resilience
- **Saved Backup Profiles & UUID Auto-Detection:** Stores profiles in `~/.config/brosync/profiles.json` and dynamically resolves external drives by stable partition UUID (`/dev/disk/by-uuid`) even if mount paths change.
- **Hotplug Watcher & Native Notifications:** Automatically refreshes detected USB drives & Android MTP devices, runs quick-scans for matching profiles, and sends Ubuntu desktop notifications (`notify-send`).
- **Chunk-Verified Resumable Copy & BLAKE3 Read-Back:** Large files (`>= 100 MiB`) write `.part` + `.resume.json` (16 MiB chunk hashes) so interrupted transfers resume cleanly; optional post-copy BLAKE3 verification detects faulty USB cables/storage.
- **Backup History, Export & Rolling Logs:** Persists run history (`~/.local/share/brosync/history.json`) with per-file logs, `.json`/`.csv`/`.txt` export, and 2 MiB rotating diagnostic logs (`~/.local/share/brosync/logs/brosync.log`).

### Phase 3 — Versioning, Move Detection & Offline Drive Catalog
- **Safe Versioning (`_BroSync_Archive`):** Archives replaced or deleted destination files into `<destination>/_BroSync_Archive/<YYYY-MM-DD_HHMMSS>/` with configurable retention policies (max versions, max days, max GB) and a built-in Time-Machine **Archive Restore** modal.
- **Smart Move & Rename Detection:** Two-stage BLAKE3 fingerprinting (64 KB start/middle/end + full confirmation, same-filesystem check, 1-to-many safe) executes instant `fs::rename` on moved folders/files with **Cyan (`Moved`)** badges.
- **Offline Drive Catalog (SQLite + FTS5):** Automatically indexes backed-up drives into `~/.local/share/brosync/brosync.db` for sub-20 ms search across unplugged drives + a **Cross-Drive Duplicate Finder**.

### Phase 4 — Companion CLI, Throttling, Encryption & Cross-Platform CI/CD
- **Companion Headless CLI (`brosync-cli`):** Script- and cron-friendly CLI (`drives`, `diff`, `run`, `search`, `index`, `decrypt`) with live `indicatif` progress bars.
- **I/O Bandwidth Throttling & SSD Adaptive Concurrency:** Token-bucket rate limiter (`5`–`100 MB/s` or `Unlimited`), storage-aware concurrency (`1` worker for rotational HDDs / `3` workers for external SSDs via `/sys/block/*/queue/rotational`), and per-profile auto-sync interval schedules.
- **Zero-Knowledge Vault Encryption:** Optional streaming per-chunk **ChaCha20-Poly1305 + Argon2id** encryption (`*.brosync.enc`) decryptable in the GUI Settings modal or cross-OS via `brosync-cli decrypt`.
- **Cross-Platform CI/CD:** GitHub Actions matrix ([ci-release.yml](.github/workflows/ci-release.yml)) testing `brosync-core` + `brosync-cli` + frontend and building release bundles for Linux, macOS, and Windows on every `v*` tag.

---

## Architecture

BroSync is structured as a Cargo workspace with the pure Rust sync engine cleanly decoupled from the Tauri desktop shell:

```text
BroSync/
├── Cargo.toml                     # Cargo workspace (resolver = "3", MSRV 1.86)
├── crates/
│   ├── brosync-core/              # Pure Rust engine (zero Tauri dependencies)
│   │   └── src/
│   │       ├── models.rs          # Domain types & serde IPC models
│   │       ├── ignore.rs          # globset built-in + custom ignore matcher
│   │       ├── drives.rs          # /proc/mounts, UUID/serial, HDD/SSD, Android MTP
│   │       ├── scanner.rs         # Metadata-only walkdir (skips symlinks/FIFOs/sockets)
│   │       ├── differ.rs          # Smart diff, lazy BLAKE3, FAT32/exFAT/NTFS checks
│   │       ├── rename.rs          # Two-stage Move/Rename detection (1-to-many safe)
│   │       ├── versioning.rs      # _BroSync_Archive snapshots, retention & restore
│   │       ├── catalog.rs         # SQLite + FTS5 offline drive catalog & duplicate finder
│   │       ├── crypto.rs          # ChaCha20-Poly1305 + Argon2id streaming vault
│   │       ├── profiles.rs        # Saved backup profiles & dynamic UUID resolution
│   │       ├── history.rs         # Run history & JSON/CSV/TXT report exporters
│   │       └── executor.rs        # Atomic/resumable copy, throttling, SSD workers, flush
│   └── brosync-cli/               # Headless companion CLI (clap + indicatif)
├── src-tauri/                     # Tauri v2 desktop bridge, hotplug watcher & rolling logs
├── src/                           # React 19 + TypeScript + Tailwind CSS v4 frontend
├── .github/workflows/
│   └── ci-release.yml             # Cross-platform CI tests & release bundles
└── docs/
    ├── PLAN_MVP.md                # Phase 1 architecture & verification blueprint
    └── ROADMAP_NEXT_PHASES.md     # Phases 2–4 roadmap & technical design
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
# Run Rust core unit & integration tests (33 tests)
cargo test -p brosync-core

# Build companion headless CLI
cargo build -p brosync-cli --release

# Typecheck and build frontend
npx tsc --noEmit && npm run build

# Build optimized Linux desktop binary (without packaging bundle)
npx tauri build --no-bundle
```

### 4. Local Linux Installation (No `sudo` Required)
After building both release binaries (`target/release/brosync` & `target/release/brosync-cli`):

```bash
mkdir -p ~/.local/bin ~/.local/share/icons/hicolor/128x128/apps ~/.local/share/applications
cp target/release/brosync ~/.local/bin/brosync
cp target/release/brosync-cli ~/.local/bin/brosync-cli
chmod +x ~/.local/bin/brosync ~/.local/bin/brosync-cli
cp src-tauri/icons/icon.png ~/.local/share/icons/hicolor/128x128/apps/brosync.png
```

---

## Companion CLI Usage (`brosync-cli`)

```bash
brosync-cli drives                                       # List mounted USB drives (HDD/SSD) & Android MTP
brosync-cli diff ~/Photos /media/WD/Photos               # Colored diff preview
brosync-cli run --profile "Work Projects" --throttle 50  # Run saved profile with 50 MB/s cap
brosync-cli search "invoice_2026"                        # Search offline SQLite FTS5 drive catalog
brosync-cli index /media/user/WD_2TB                     # Index a mounted drive into the catalog
brosync-cli decrypt /media/WD/Vault ~/Restored --passphrase "secret"
```

## Roadmap Status

- [x] **Phase 1 (MVP):** Virtualized Smart Diff tree, Fast/Size-Only/Lazy-BLAKE3 comparison, Safe Copy & Mirror, USB + Android MTP detection, FS compatibility checks, atomic copy + `syncfs`, circuit breaker, Trash guardrail, Retry Failed.
- [x] **Phase 2:** Saved backup profiles, USB drive UUID auto-detection + hotplug watcher & desktop notifications, chunk-verified resumable copy, post-copy BLAKE3 verify, backup history + JSON/CSV/TXT export & rolling logs.
- [x] **Phase 3:** `_BroSync_Archive` file versioning + retention + Restore UI, two-stage Move/Rename detection, SQLite + FTS5 Offline Drive Catalog & Cross-Drive Duplicate Finder.
- [x] **Phase 4:** Companion CLI (`brosync-cli`), Token-Bucket I/O throttling + SSD adaptive concurrency, auto-sync scheduling, ChaCha20-Poly1305 + Argon2id zero-knowledge vault encryption, and GitHub Actions cross-platform release workflow.

See [docs/PLAN_MVP.md](docs/PLAN_MVP.md) and [docs/ROADMAP_NEXT_PHASES.md](docs/ROADMAP_NEXT_PHASES.md) for full technical designs.
