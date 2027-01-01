use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use brosync_core::{
    append_history, decrypt_path, default_catalog_db_path, default_history_path,
    default_profiles_path, execute_sync, generate_history_id, index_drive_snapshot,
    list_mounted_drives, load_profiles, mark_profile_synced, resolve_profile, scan_and_diff,
    search_catalog, split_path_into_drive_and_relative, CompareMethod, DeviceKind, DiffStatus,
    IgnoreMatcher, ScanPhase, ScanRequest, SyncActionItem, SyncActionKind, SyncHistoryEntry,
    SyncMode, SyncRequest,
};
use clap::{Parser, Subcommand, ValueEnum};
use indicatif::{ProgressBar, ProgressStyle};

#[derive(Parser)]
#[command(
    name = "brosync-cli",
    version,
    about = "BroSync companion CLI — diff-first backup, offline drive catalog, and vault decryption"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    SafeCopy,
    Mirror,
}

impl From<ModeArg> for SyncMode {
    fn from(m: ModeArg) -> Self {
        match m {
            ModeArg::SafeCopy => SyncMode::SafeCopy,
            ModeArg::Mirror => SyncMode::Mirror,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CompareArg {
    Fast,
    SizeOnly,
    Blake3,
}

impl From<CompareArg> for CompareMethod {
    fn from(c: CompareArg) -> Self {
        match c {
            CompareArg::Fast => CompareMethod::FastMetadata,
            CompareArg::SizeOnly => CompareMethod::SizeOnly,
            CompareArg::Blake3 => CompareMethod::ContentHash,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// List mounted external drives and Android MTP devices
    Drives,

    /// Scan and print a colored diff summary without copying or deleting
    Diff {
        source: String,
        destination: String,
        #[arg(long, value_enum, default_value_t = ModeArg::SafeCopy)]
        mode: ModeArg,
        #[arg(long, value_enum, default_value_t = CompareArg::Fast)]
        compare: CompareArg,
        #[arg(long)]
        no_moves: bool,
        /// Treat destination as an encrypted BroSync vault (*.brosync.enc)
        #[arg(long)]
        encrypted: bool,
        #[arg(long = "ignore")]
        ignore: Vec<String>,
        #[arg(long, default_value_t = 40)]
        limit: usize,
    },

    /// Execute a saved profile or ad-hoc backup with live progress bar
    Run {
        /// Saved profile name or ID (resolves external drive UUID dynamically)
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        dest: Option<String>,
        #[arg(long, value_enum)]
        mode: Option<ModeArg>,
        #[arg(long, value_enum)]
        compare: Option<CompareArg>,
        #[arg(long)]
        permanent_delete: bool,
        #[arg(long)]
        verify: bool,
        #[arg(long)]
        archive: bool,
        #[arg(long)]
        no_moves: bool,
        /// Bandwidth throttle in MB/s (e.g. 20)
        #[arg(long)]
        throttle: Option<u64>,
        /// Parallel copy workers (1-4; default auto: 1 HDD / 3 SSD)
        #[arg(long)]
        workers: Option<usize>,
        /// Optional passphrase to encrypt backed-up files (ChaCha20-Poly1305 + Argon2id)
        #[arg(long)]
        encrypt_passphrase: Option<String>,
        #[arg(long = "ignore")]
        ignore: Vec<String>,
    },

    /// Search files across all indexed offline & online drives (SQLite FTS5)
    Search {
        query: String,
        #[arg(long)]
        drive: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Index a currently mounted external drive into the offline SQLite catalog
    Index { mount_point: String },

    /// Decrypt a BroSync encrypted file (.brosync.enc) or vault folder
    Decrypt {
        input: String,
        output_dir: String,
        #[arg(long)]
        passphrase: String,
    },
}

fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut i = 0;
    while val >= 1024.0 && i < units.len() - 1 {
        val /= 1024.0;
        i += 1;
    }
    if i == 0 || val >= 100.0 {
        format!("{val:.0} {}", units[i])
    } else {
        format!("{val:.1} {}", units[i])
    }
}

fn cmd_drives() -> ExitCode {
    let drives = list_mounted_drives();
    if drives.is_empty() {
        println!("No external drives or Android MTP devices detected.");
        return ExitCode::SUCCESS;
    }
    println!(
        "{:<26} {:<8} {:<8} {:<12} {:<20} MOUNT POINT",
        "NAME", "TYPE", "FS", "FREE", "UUID"
    );
    println!("{}", "-".repeat(102));
    for d in drives {
        let kind_str = match d.kind {
            DeviceKind::AndroidMtp => "MTP",
            DeviceKind::ExternalDrive => match d.is_rotational {
                Some(false) => "SSD",
                Some(true) => "HDD",
                None => "USB",
            },
        };
        println!(
            "{:<26} {:<8} {:<8} {:<12} {:<20} {}",
            d.name,
            kind_str,
            d.fs_type,
            fmt_bytes(d.free_bytes),
            d.uuid.as_deref().unwrap_or("-"),
            d.mount_point
        );
    }
    ExitCode::SUCCESS
}

#[allow(clippy::too_many_arguments)]
fn cmd_diff(
    source: String,
    destination: String,
    mode: SyncMode,
    compare_method: CompareMethod,
    detect_moves: bool,
    encrypted_mode: bool,
    ignore_patterns: Vec<String>,
    limit: usize,
) -> ExitCode {
    let cancel = AtomicBool::new(false);
    let spinner = ProgressBar::new_spinner();
    spinner.set_message("Scanning Source & Destination...");

    let res = scan_and_diff(
        &ScanRequest {
            source,
            destination,
            mode,
            compare_method,
            ignore_patterns,
            detect_moves,
            encrypted_mode,
        },
        &cancel,
        |evt| {
            spinner.set_message(format!("{:?}: {} files", evt.phase, evt.files_scanned));
            spinner.tick();
        },
    );
    spinner.finish_and_clear();

    match res {
        Ok(scan) => {
            let s = &scan.summary;
            println!(
                "Diff Summary ({} ms) — Dest FS: {} ({} free)",
                s.scan_duration_ms,
                scan.dest_fs_type,
                fmt_bytes(scan.dest_free_bytes)
            );
            println!(
                "  \x1b[32mNew:\x1b[0m {} ({})  \x1b[33mModified:\x1b[0m {} ({})  \x1b[36mMoved:\x1b[0m {} ({})  \x1b[31mDest-Only:\x1b[0m {} ({})  Identical: {}",
                s.new_count,
                fmt_bytes(s.new_bytes),
                s.modified_count,
                fmt_bytes(s.modified_bytes),
                s.moved_count,
                fmt_bytes(s.moved_bytes),
                s.dest_only_count,
                fmt_bytes(s.dest_only_bytes),
                s.identical_count,
            );
            if !scan.warnings.is_empty() {
                println!("  \x1b[33mWarnings:\x1b[0m {}", scan.warnings.len());
            }

            let mut shown = 0usize;
            for e in &scan.entries {
                if e.status == DiffStatus::Identical {
                    continue;
                }
                if shown >= limit {
                    println!("  ... (truncated; pass --limit to show more)");
                    break;
                }
                let tag = match e.status {
                    DiffStatus::New => "\x1b[32m[NEW]\x1b[0m",
                    DiffStatus::Modified => "\x1b[33m[MOD]\x1b[0m",
                    DiffStatus::Moved => "\x1b[36m[MOV]\x1b[0m",
                    DiffStatus::DestinationOnly => "\x1b[31m[DEL]\x1b[0m",
                    DiffStatus::Identical => "[EQ ]",
                };
                if let Some(old) = &e.moved_from {
                    println!(
                        "  {tag} {} <- {} ({})",
                        e.relative_path,
                        old,
                        fmt_bytes(e.src_size.unwrap_or(0))
                    );
                } else {
                    println!(
                        "  {tag} {} ({})",
                        e.relative_path,
                        fmt_bytes(e.src_size.or(e.dst_size).unwrap_or(0))
                    );
                }
                shown += 1;
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_run(
    profile_query: Option<String>,
    source_arg: Option<String>,
    dest_arg: Option<String>,
    mode_arg: Option<ModeArg>,
    compare_arg: Option<CompareArg>,
    permanent_delete: bool,
    verify_flag: bool,
    archive_flag: bool,
    no_moves: bool,
    throttle_mb: Option<u64>,
    workers: Option<usize>,
    encrypt_passphrase: Option<String>,
    ignore_arg: Vec<String>,
) -> ExitCode {
    let mut profile_id: Option<String> = None;
    let mut profile_name: Option<String> = None;
    let mut source = source_arg.unwrap_or_default();
    let mut destination = dest_arg.unwrap_or_default();
    let mut mode = mode_arg.map(SyncMode::from).unwrap_or(SyncMode::SafeCopy);
    let mut compare_method = compare_arg
        .map(CompareMethod::from)
        .unwrap_or(CompareMethod::FastMetadata);
    let mut use_trash = !permanent_delete;
    let mut verify_after_copy = verify_flag;
    let mut archive_before_overwrite = archive_flag;
    let mut detect_moves = !no_moves;
    let mut ignore_patterns = ignore_arg;
    let mut max_bytes_per_sec = throttle_mb.map(|mb| mb * 1024 * 1024);

    if let Some(q) = profile_query {
        let profiles = match load_profiles(&default_profiles_path()) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("Failed to load profiles: {e}");
                return ExitCode::FAILURE;
            }
        };
        let found = profiles
            .iter()
            .find(|p| p.id == q || p.name.eq_ignore_ascii_case(&q));
        let Some(p) = found else {
            eprintln!("Profile '{q}' not found.");
            return ExitCode::FAILURE;
        };
        let drives = list_mounted_drives();
        let resolved = resolve_profile(p, &drives);
        if !resolved.drive_online {
            eprintln!(
                "Target drive for profile '{}' is offline (expected {}).",
                p.name, resolved.resolved_dest_path
            );
            return ExitCode::FAILURE;
        }
        profile_id = Some(p.id.clone());
        profile_name = Some(p.name.clone());
        source = p.source_path.clone();
        destination = resolved.resolved_dest_path;
        mode = mode_arg.map(SyncMode::from).unwrap_or(p.sync_mode);
        compare_method = compare_arg
            .map(CompareMethod::from)
            .unwrap_or(p.compare_method);
        if !permanent_delete {
            use_trash = p.use_trash;
        }
        verify_after_copy = verify_flag || p.verify_after_copy;
        archive_before_overwrite = archive_flag || p.archive_before_overwrite;
        detect_moves = !no_moves && p.detect_moves;
        if ignore_patterns.is_empty() {
            ignore_patterns = p.ignore_patterns.clone();
        }
        if max_bytes_per_sec.is_none() {
            max_bytes_per_sec = p.max_bytes_per_sec;
        }
    }

    if source.is_empty() || destination.is_empty() {
        eprintln!("Specify either --profile <name> or both --source <dir> and --dest <dir>.");
        return ExitCode::FAILURE;
    }

    let encrypted_mode = encrypt_passphrase
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());

    let cancel = AtomicBool::new(false);
    let scan = match scan_and_diff(
        &ScanRequest {
            source: source.clone(),
            destination: destination.clone(),
            mode,
            compare_method,
            ignore_patterns,
            detect_moves,
            encrypted_mode,
        },
        &cancel,
        |_| {},
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Scan failed: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut actions = Vec::new();
    for e in &scan.entries {
        if !e.default_selected {
            continue;
        }
        let action = match e.status {
            DiffStatus::New => SyncActionKind::CopyNew,
            DiffStatus::Modified => SyncActionKind::OverwriteModified,
            DiffStatus::Moved => SyncActionKind::MoveRenamed,
            DiffStatus::DestinationOnly if mode == SyncMode::Mirror => {
                SyncActionKind::DeleteDestOnly
            }
            _ => continue,
        };
        actions.push(SyncActionItem {
            relative_path: e.relative_path.clone(),
            action,
            expected_src_size: e.src_size,
            expected_src_mtime: e.src_mtime,
            move_from_path: e.moved_from.clone(),
        });
    }

    if actions.is_empty() {
        println!("Everything is already up to date.");
        return ExitCode::SUCCESS;
    }

    let pb = ProgressBar::new(scan.summary.transfer_bytes.max(1));
    pb.set_style(
        ProgressStyle::with_template(
            "{spinner:.green} [{elapsed_precise}] [{bar:32.cyan/blue}] {bytes}/{total_bytes} ({bytes_per_sec}, ETA {eta}) {msg}",
        )
        .unwrap()
        .progress_chars("=>-"),
    );

    let req = SyncRequest {
        scan_id: scan.scan_id,
        source: source.clone(),
        destination: destination.clone(),
        mode,
        use_trash,
        verify_after_copy,
        archive_before_overwrite,
        archive_retention: None,
        max_bytes_per_sec,
        parallel_workers: workers,
        encrypt_passphrase,
        profile_id: profile_id.clone(),
        profile_name: profile_name.clone(),
        compare_method: Some(compare_method),
        actions,
    };

    let report = match execute_sync(&req, &cancel, |evt| {
        pb.set_position(evt.bytes_transferred.min(evt.total_bytes.max(1)));
        pb.set_message(evt.current_file);
    }) {
        Ok(r) => r,
        Err(e) => {
            pb.finish_and_clear();
            eprintln!("Sync failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    pb.finish_and_clear();

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let _ = append_history(
        &default_history_path(),
        SyncHistoryEntry {
            id: generate_history_id(),
            timestamp: now_secs,
            profile_id: profile_id.clone(),
            profile_name,
            source,
            destination: destination.clone(),
            mode,
            compare_method,
            verify_after_copy,
            report: report.clone(),
        },
    );

    if !report.cancelled && report.aborted_reason.is_none() {
        if let Some(pid) = profile_id.as_deref() {
            let _ = mark_profile_synced(&default_profiles_path(), pid, now_secs);
        }
        // Refresh offline SQLite drive catalog when destination is on an external drive
        let drives = list_mounted_drives();
        if let Some((drive, rel_subpath)) =
            split_path_into_drive_and_relative(&destination, &drives)
        {
            if drive.uuid.is_some() {
                if let Ok(ignore) = IgnoreMatcher::from_patterns(&[], true) {
                    let idx_cancel = AtomicBool::new(false);
                    if let Ok(scan_after) = brosync_core::scanner::scan_directory(
                        Path::new(&destination),
                        &ignore,
                        ScanPhase::ScanningDestination,
                        &idx_cancel,
                        &mut |_| {},
                    ) {
                        let files: Vec<_> = scan_after.files.into_values().collect();
                        let _ = index_drive_snapshot(
                            &default_catalog_db_path(),
                            &drive,
                            &rel_subpath,
                            &files,
                        );
                    }
                }
            }
        }
    }

    println!(
        "Done in {} ms — copied: {}, updated: {}, moved: {}, archived: {}, encrypted: {}, verified: {}, deleted: {}, failed: {}",
        report.duration_ms,
        report.copied_count,
        report.updated_count,
        report.moved_count,
        report.archived_count,
        report.encrypted_count,
        report.verified_count,
        report.deleted_count,
        report.failed_items.len()
    );

    if let Some(reason) = report.aborted_reason {
        eprintln!("Aborted: {reason}");
        return ExitCode::FAILURE;
    }
    if !report.failed_items.is_empty() {
        for fi in &report.failed_items {
            eprintln!("  FAILED {}: {}", fi.action.relative_path, fi.error);
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_search(query: String, drive: Option<String>, limit: usize) -> ExitCode {
    let live = list_mounted_drives();
    match search_catalog(
        &default_catalog_db_path(),
        &query,
        drive.as_deref(),
        &live,
        limit,
    ) {
        Ok(hits) => {
            if hits.is_empty() {
                println!("No matches for '{query}' in offline drive catalog.");
                return ExitCode::SUCCESS;
            }
            for h in hits {
                let status = if h.drive_online { "ONLINE " } else { "OFFLINE" };
                let full_rel = if h.root_subpath.is_empty() {
                    h.relative_path
                } else {
                    format!("{}/{}", h.root_subpath, h.relative_path)
                };
                println!(
                    "[{status}] {:<20} {:>10}  {}",
                    h.drive_label,
                    fmt_bytes(h.size_bytes),
                    full_rel
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Search failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_index(mount_point: String) -> ExitCode {
    let drives = list_mounted_drives();
    let Some((drive, rel)) = split_path_into_drive_and_relative(&mount_point, &drives) else {
        eprintln!("Drive at '{mount_point}' is not currently mounted.");
        return ExitCode::FAILURE;
    };
    let Ok(ignore) = IgnoreMatcher::from_patterns(&[], true) else {
        return ExitCode::FAILURE;
    };
    let cancel = AtomicBool::new(false);
    match brosync_core::scanner::scan_directory(
        Path::new(&mount_point),
        &ignore,
        ScanPhase::ScanningDestination,
        &cancel,
        &mut |_| {},
    ) {
        Ok(scan) => {
            let files: Vec<_> = scan.files.into_values().collect();
            match index_drive_snapshot(&default_catalog_db_path(), &drive, &rel, &files) {
                Ok(n) => {
                    println!("Indexed {n} files from '{}' into offline catalog.", drive.name);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Catalog write failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(e) => {
            eprintln!("Scan failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_decrypt(input: String, output_dir: String, passphrase: String) -> ExitCode {
    match decrypt_path(Path::new(&input), Path::new(&output_dir), &passphrase) {
        Ok(n) => {
            println!("Decrypted {n} file(s) into '{output_dir}'.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Decryption failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Drives => cmd_drives(),
        Commands::Diff {
            source,
            destination,
            mode,
            compare,
            no_moves,
            encrypted,
            ignore,
            limit,
        } => cmd_diff(
            source,
            destination,
            mode.into(),
            compare.into(),
            !no_moves,
            encrypted,
            ignore,
            limit,
        ),
        Commands::Run {
            profile,
            source,
            dest,
            mode,
            compare,
            permanent_delete,
            verify,
            archive,
            no_moves,
            throttle,
            workers,
            encrypt_passphrase,
            ignore,
        } => cmd_run(
            profile,
            source,
            dest,
            mode,
            compare,
            permanent_delete,
            verify,
            archive,
            no_moves,
            throttle,
            workers,
            encrypt_passphrase,
            ignore,
        ),
        Commands::Search {
            query,
            drive,
            limit,
        } => cmd_search(query, drive, limit),
        Commands::Index { mount_point } => cmd_index(mount_point),
        Commands::Decrypt {
            input,
            output_dir,
            passphrase,
        } => cmd_decrypt(input, output_dir, passphrase),
    }
}
