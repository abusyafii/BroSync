use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use brosync_core::{
    append_history, decrypt_path, default_catalog_db_path, default_history_path,
    default_profiles_path, execute_sync, generate_history_id, get_profile_passphrase,
    index_drive_snapshot, list_mounted_drives, load_profiles, mark_profile_synced, resolve_profile,
    safe_eject_drive, scan_and_diff, search_catalog, split_path_into_drive_and_relative,
    verify_drive_integrity, CompareMethod, DeviceKind, DiffStatus, IgnoreMatcher, ScanPhase,
    ScanRequest, SymlinkPolicy, SyncActionItem, SyncActionKind, SyncHistoryEntry, SyncMode,
    SyncRequest,
};
use clap::{Parser, Subcommand, ValueEnum};
use indicatif::{ProgressBar, ProgressStyle};

#[derive(Parser)]
#[command(
    name = "brosync-cli",
    version,
    about = "BroSync companion CLI — diff-first backup, batch profiles, offline catalog, bit-rot scrub, and vault decryption"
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

#[derive(Clone, Copy, ValueEnum)]
enum SymlinkArg {
    Skip,
    Follow,
    Preserve,
}

impl From<SymlinkArg> for SymlinkPolicy {
    fn from(s: SymlinkArg) -> Self {
        match s {
            SymlinkArg::Skip => SymlinkPolicy::Skip,
            SymlinkArg::Follow => SymlinkPolicy::Follow,
            SymlinkArg::Preserve => SymlinkPolicy::Preserve,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// List mounted external drives, Android MTP devices, and network shares
    Drives {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// List saved backup profiles and whether their target drive is online
    Profiles {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// Safely flush, unmount, and power off an external drive
    Eject {
        mount_point: String,
        #[arg(long)]
        json: bool,
    },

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
        /// Honor .brosyncignore and .gitignore files in source/destination
        #[arg(long)]
        respect_ignore_files: bool,
        /// Include empty directories in scan
        #[arg(long)]
        empty_dirs: bool,
        /// How to handle symbolic links
        #[arg(long, value_enum, default_value_t = SymlinkArg::Skip)]
        symlinks: SymlinkArg,
        #[arg(long = "ignore")]
        ignore: Vec<String>,
        #[arg(long, default_value_t = 40)]
        limit: usize,
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// Execute a saved profile, batch of online profiles, or ad-hoc backup with live progress bar
    Run {
        /// Saved profile name or ID (resolves external drive UUID dynamically)
        #[arg(long)]
        profile: Option<String>,
        /// Comma-separated list of saved profile names or IDs to run in sequence
        #[arg(long)]
        profiles: Option<String>,
        /// Run all saved profiles whose target drive is currently online
        #[arg(long)]
        all_online: bool,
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
        /// Honor .brosyncignore and .gitignore files
        #[arg(long)]
        respect_ignore_files: bool,
        /// Recreate empty directories on destination
        #[arg(long)]
        empty_dirs: bool,
        /// Symbolic link handling policy
        #[arg(long, value_enum)]
        symlinks: Option<SymlinkArg>,
        /// Bandwidth throttle in MB/s (e.g. 20)
        #[arg(long)]
        throttle: Option<u64>,
        /// Parallel copy workers (1-4; default auto: 1 HDD / 3 SSD)
        #[arg(long)]
        workers: Option<usize>,
        /// [Deprecated: prefer --passphrase-env / --passphrase-file / --passphrase-prompt]
        #[arg(long)]
        encrypt_passphrase: Option<String>,
        /// Read vault encryption passphrase from an environment variable
        #[arg(long)]
        passphrase_env: Option<String>,
        /// Read vault encryption passphrase from a file (first line)
        #[arg(long)]
        passphrase_file: Option<String>,
        /// Prompt interactively for vault passphrase without echoing
        #[arg(long)]
        passphrase_prompt: bool,
        /// Shell command to run before backup
        #[arg(long)]
        pre_hook: Option<String>,
        /// Shell command to run after backup completes
        #[arg(long)]
        post_hook: Option<String>,
        /// Safely eject destination external drive after successful backup
        #[arg(long)]
        eject_after: bool,
        #[arg(long = "ignore")]
        ignore: Vec<String>,
        /// Output machine-readable JSON summary
        #[arg(long)]
        json: bool,
    },

    /// Search files across all indexed offline & online drives (SQLite FTS5)
    Search {
        query: String,
        #[arg(long)]
        drive: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },

    /// Index a currently mounted external drive into the offline SQLite catalog
    Index { mount_point: String },

    /// Cold-Storage Integrity Audit (BLAKE3 bit-rot scrub) on an indexed connected drive
    Verify {
        mount_point: String,
        /// Compute and store baseline BLAKE3 hashes for cataloged files not yet hashed
        #[arg(long)]
        seed_hashes: bool,
        #[arg(long)]
        json: bool,
    },

    /// Decrypt a BroSync encrypted file (.brosync.enc) or vault folder
    Decrypt {
        input: String,
        output_dir: String,
        /// [Deprecated: prefer --passphrase-env / --passphrase-file / --passphrase-prompt]
        #[arg(long)]
        passphrase: Option<String>,
        #[arg(long)]
        passphrase_env: Option<String>,
        #[arg(long)]
        passphrase_file: Option<String>,
        #[arg(long)]
        passphrase_prompt: bool,
    },
}

struct CliSleepInhibitor {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    child: Option<std::process::Child>,
}

impl CliSleepInhibitor {
    fn acquire(reason: &str) -> Self {
        #[cfg(target_os = "linux")]
        {
            let child = Command::new("systemd-inhibit")
                .args([
                    "--what=sleep:idle",
                    "--who=brosync-cli",
                    &format!("--why={reason}"),
                    "--mode=block",
                    "cat",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            Self { child }
        }
        #[cfg(target_os = "macos")]
        {
            let _ = reason;
            let pid = std::process::id().to_string();
            let child = Command::new("caffeinate")
                .args(["-di", "-w", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            Self { child }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = reason;
            Self {}
        }
    }
}

impl Drop for CliSleepInhibitor {
    fn drop(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn prompt_passphrase_no_echo(prompt: &str) -> Result<String, String> {
    eprint!("{prompt}");
    let _ = io::stderr().flush();

    #[cfg(unix)]
    let disabled_echo = Command::new("stty")
        .arg("-echo")
        .stdin(Stdio::inherit())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    let mut line = String::new();
    let read_res = io::stdin().read_line(&mut line);

    #[cfg(unix)]
    if disabled_echo {
        let _ = Command::new("stty")
            .arg("echo")
            .stdin(Stdio::inherit())
            .status();
        eprintln!();
    }

    read_res.map_err(|e| format!("Failed to read passphrase: {e}"))?;
    Ok(line.trim_end_matches(&['\r', '\n'][..]).to_string())
}

fn resolve_cli_passphrase(
    raw: Option<String>,
    env_var: Option<String>,
    file_path: Option<String>,
    prompt: bool,
) -> Result<Option<String>, String> {
    if let Some(var) = env_var {
        let val = std::env::var(&var)
            .map_err(|_| format!("Environment variable '{var}' is not set"))?;
        return Ok(Some(val));
    }
    if let Some(path) = file_path {
        let content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read passphrase file '{path}': {e}"))?;
        let first_line = content
            .lines()
            .next()
            .unwrap_or_default()
            .trim_end_matches(&['\r', '\n'][..])
            .to_string();
        return Ok(Some(first_line));
    }
    if prompt {
        return Ok(Some(prompt_passphrase_no_echo("Vault passphrase: ")?));
    }
    if let Some(p) = raw {
        eprintln!(
            "Warning: passing passphrases on the command line may expose them in shell history/process list. Prefer --passphrase-env, --passphrase-file, or --passphrase-prompt."
        );
        return Ok(Some(p));
    }
    Ok(None)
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

fn cmd_drives(json: bool) -> ExitCode {
    let drives = list_mounted_drives();
    if json {
        println!("{}", serde_json::to_string_pretty(&drives).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    if drives.is_empty() {
        println!("No external drives, Android MTP devices, or network shares detected.");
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
            DeviceKind::NetworkShare => "NET",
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

fn cmd_profiles(json: bool) -> ExitCode {
    let profiles = match load_profiles(&default_profiles_path()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to load profiles: {e}");
            return ExitCode::FAILURE;
        }
    };
    let drives = list_mounted_drives();
    let resolved: Vec<_> = profiles.iter().map(|p| resolve_profile(p, &drives)).collect();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&resolved).unwrap_or_default()
        );
        return ExitCode::SUCCESS;
    }
    if resolved.is_empty() {
        println!("No saved backup profiles.");
        return ExitCode::SUCCESS;
    }
    println!(
        "{:<24} {:<10} {:<10} {:<30} DESTINATION",
        "NAME", "STATUS", "MODE", "SOURCE"
    );
    println!("{}", "-".repeat(104));
    for r in resolved {
        let st = if r.drive_online { "ONLINE" } else { "OFFLINE" };
        let mode = match r.profile.sync_mode {
            SyncMode::SafeCopy => "safeCopy",
            SyncMode::Mirror => "mirror",
        };
        println!(
            "{:<24} {:<10} {:<10} {:<30} {}",
            r.profile.name, st, mode, r.profile.source_path, r.resolved_dest_path
        );
    }
    ExitCode::SUCCESS
}

fn cmd_eject(mount_point: String, json: bool) -> ExitCode {
    match safe_eject_drive(Path::new(&mount_point)) {
        Ok(res) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
            } else {
                println!("{}", res.message);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Safe eject failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_diff(
    source: String,
    destination: String,
    mode: SyncMode,
    compare_method: CompareMethod,
    detect_moves: bool,
    encrypted_mode: bool,
    respect_ignore_files: bool,
    sync_empty_dirs: bool,
    symlink_policy: SymlinkPolicy,
    ignore_patterns: Vec<String>,
    limit: usize,
    json: bool,
) -> ExitCode {
    let cancel = AtomicBool::new(false);
    let spinner = if !json {
        let pb = ProgressBar::new_spinner();
        pb.set_message("Scanning Source & Destination...");
        Some(pb)
    } else {
        None
    };

    let res = scan_and_diff(
        &ScanRequest {
            source,
            destination,
            mode,
            compare_method,
            ignore_patterns,
            detect_moves,
            encrypted_mode,
            respect_ignore_files,
            sync_empty_dirs,
            symlink_policy,
        },
        &cancel,
        |evt| {
            if let Some(sp) = &spinner {
                sp.set_message(format!("{:?}: {} files", evt.phase, evt.files_scanned));
                sp.tick();
            }
        },
    );
    if let Some(sp) = spinner {
        sp.finish_and_clear();
    }

    match res {
        Ok(scan) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&scan).unwrap_or_default());
                return ExitCode::SUCCESS;
            }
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
            if !scan.empty_dirs_to_create.is_empty() {
                println!("  Empty directories to create: {}", scan.empty_dirs_to_create.len());
            }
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
fn run_single_sync(
    profile_query: Option<String>,
    source_arg: Option<String>,
    dest_arg: Option<String>,
    mode_arg: Option<ModeArg>,
    compare_arg: Option<CompareArg>,
    permanent_delete: bool,
    verify_flag: bool,
    archive_flag: bool,
    no_moves: bool,
    respect_ignore_flag: bool,
    empty_dirs_flag: bool,
    symlinks_arg: Option<SymlinkArg>,
    throttle_mb: Option<u64>,
    workers: Option<usize>,
    mut encrypt_passphrase: Option<String>,
    pre_hook_arg: Option<String>,
    post_hook_arg: Option<String>,
    eject_after: bool,
    ignore_arg: Vec<String>,
    json: bool,
) -> ExitCode {
    let _inhibitor = CliSleepInhibitor::acquire("BroSync CLI backup in progress");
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
    let mut respect_ignore_files = respect_ignore_flag;
    let mut sync_empty_dirs = empty_dirs_flag;
    let mut symlink_policy = symlinks_arg.map(SymlinkPolicy::from).unwrap_or_default();
    let mut ignore_patterns = ignore_arg;
    let mut max_bytes_per_sec = throttle_mb.map(|mb| mb * 1024 * 1024);
    let mut pre_sync_hook = pre_hook_arg;
    let mut post_sync_hook = post_hook_arg;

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
        respect_ignore_files = respect_ignore_flag || p.respect_ignore_files;
        sync_empty_dirs = empty_dirs_flag || p.sync_empty_dirs;
        if symlinks_arg.is_none() {
            symlink_policy = p.symlink_policy;
        }
        if ignore_patterns.is_empty() {
            ignore_patterns = p.ignore_patterns.clone();
        }
        if max_bytes_per_sec.is_none() {
            max_bytes_per_sec = p.max_bytes_per_sec;
        }
        if pre_sync_hook.is_none() {
            pre_sync_hook = p.pre_sync_hook.clone();
        }
        if post_sync_hook.is_none() {
            post_sync_hook = p.post_sync_hook.clone();
        }
        if encrypt_passphrase.is_none() && p.use_keyring {
            encrypt_passphrase = get_profile_passphrase(&p.id).ok().flatten();
        }
    }

    if source.is_empty() || destination.is_empty() {
        eprintln!("Specify --profile <name>, --all-online, --profiles <list>, or both --source and --dest.");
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
            respect_ignore_files,
            sync_empty_dirs,
            symlink_policy,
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

    if actions.is_empty() && scan.empty_dirs_to_create.is_empty() {
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&brosync_core::SyncReport::default())
                    .unwrap_or_default()
            );
        } else {
            println!("Everything is already up to date.");
        }
        return ExitCode::SUCCESS;
    }

    let pb = if !json {
        let bar = ProgressBar::new(scan.summary.transfer_bytes.max(1));
        bar.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{elapsed_precise}] [{bar:32.cyan/blue}] {bytes}/{total_bytes} ({bytes_per_sec}, ETA {eta}) {msg}",
            )
            .unwrap()
            .progress_chars("=>-"),
        );
        Some(bar)
    } else {
        None
    };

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
        sync_empty_dirs,
        empty_dirs: scan.empty_dirs_to_create,
        symlink_policy,
        pre_sync_hook,
        post_sync_hook,
        actions,
    };

    let report = match execute_sync(&req, &cancel, |evt| {
        if let Some(bar) = &pb {
            bar.set_position(evt.bytes_transferred.min(evt.total_bytes.max(1)));
            bar.set_message(evt.current_file);
        }
    }) {
        Ok(r) => r,
        Err(e) => {
            if let Some(bar) = pb {
                bar.finish_and_clear();
            }
            eprintln!("Sync failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(bar) = pb {
        bar.finish_and_clear();
    }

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
                        let verified_hashes: std::collections::HashMap<String, String> = report
                            .action_logs
                            .iter()
                            .filter_map(|log| {
                                log.verified_hash
                                    .as_ref()
                                    .map(|h| (log.relative_path.clone(), h.clone()))
                            })
                            .collect();
                        let mut files: Vec<_> = scan_after.files.into_values().collect();
                        for f in &mut files {
                            if let Some(h) = verified_hashes.get(&f.relative_path) {
                                f.blake3_hash = Some(h.clone());
                            }
                        }
                        let _ = index_drive_snapshot(
                            &default_catalog_db_path(),
                            &drive,
                            &rel_subpath,
                            &files,
                        );
                    }
                }
            }
            if eject_after && report.failed_items.is_empty() {
                match safe_eject_drive(Path::new(&drive.mount_point)) {
                    Ok(ej) if !json => println!("Eject: {}", ej.message),
                    Err(e) => eprintln!("Warning: eject failed: {e}"),
                    _ => {}
                }
            }
        }
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        println!(
            "Done in {} ms — copied: {}, updated: {}, moved: {}, archived: {}, encrypted: {}, verified: {}, empty_dirs: {}, deleted: {}, failed: {}",
            report.duration_ms,
            report.copied_count,
            report.updated_count,
            report.moved_count,
            report.archived_count,
            report.encrypted_count,
            report.verified_count,
            report.empty_dirs_created,
            report.deleted_count,
            report.failed_items.len()
        );
    }

    if let Some(reason) = report.aborted_reason {
        eprintln!("Aborted: {reason}");
        return ExitCode::FAILURE;
    }
    if !report.failed_items.is_empty() {
        if !json {
            for fi in &report.failed_items {
                eprintln!("  FAILED {}: {}", fi.action.relative_path, fi.error);
            }
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_search(query: String, drive: Option<String>, limit: usize, json: bool) -> ExitCode {
    let live = list_mounted_drives();
    match search_catalog(
        &default_catalog_db_path(),
        &query,
        drive.as_deref(),
        &live,
        limit,
    ) {
        Ok(hits) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&hits).unwrap_or_default());
                return ExitCode::SUCCESS;
            }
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

fn cmd_verify(mount_point: String, seed_hashes: bool, json: bool) -> ExitCode {
    let _inhibitor = CliSleepInhibitor::acquire("BroSync cold-storage integrity audit");
    let drives = list_mounted_drives();
    let Some((drive, _)) = split_path_into_drive_and_relative(&mount_point, &drives) else {
        eprintln!("Drive at '{mount_point}' is not currently mounted.");
        return ExitCode::FAILURE;
    };
    let Some(uuid) = drive.uuid.as_deref() else {
        eprintln!("Drive '{}' has no stable UUID in catalog.", drive.name);
        return ExitCode::FAILURE;
    };
    let cancel = AtomicBool::new(false);
    let spinner = if !json {
        let sp = ProgressBar::new_spinner();
        sp.set_message(format!("Auditing '{}'...", drive.name));
        Some(sp)
    } else {
        None
    };

    match verify_drive_integrity(
        &default_catalog_db_path(),
        uuid,
        &drive.name,
        Path::new(&drive.mount_point),
        seed_hashes,
        &cancel,
        |evt| {
            if let Some(sp) = &spinner {
                sp.set_message(format!(
                    "Checked {}/{} (corrupted: {}) {}",
                    evt.checked_files, evt.total_files, evt.corrupted_so_far, evt.current_file
                ));
                sp.tick();
            }
        },
    ) {
        Ok(rep) => {
            if let Some(sp) = spinner {
                sp.finish_and_clear();
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
            } else {
                println!(
                    "Integrity Audit '{}' ({} ms, {} verified):",
                    rep.drive_label,
                    rep.duration_ms,
                    fmt_bytes(rep.bytes_verified)
                );
                println!(
                    "  OK: {}  Newly hashed: {}  Corrupted (Bit-Rot): {}  Modified: {}  Missing: {}  Unhashed: {}",
                    rep.verified_ok,
                    rep.newly_hashed_count,
                    rep.corrupted_count,
                    rep.modified_count,
                    rep.missing_count,
                    rep.unhashed_count
                );
                for issue in &rep.issues {
                    println!("  [{:?}] {} — {}", issue.status, issue.relative_path, issue.message);
                }
            }
            if rep.corrupted_count > 0 {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            if let Some(sp) = spinner {
                sp.finish_and_clear();
            }
            eprintln!("Integrity audit failed: {e}");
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
        Commands::Drives { json } => cmd_drives(json),
        Commands::Profiles { json } => cmd_profiles(json),
        Commands::Eject { mount_point, json } => cmd_eject(mount_point, json),
        Commands::Diff {
            source,
            destination,
            mode,
            compare,
            no_moves,
            encrypted,
            respect_ignore_files,
            empty_dirs,
            symlinks,
            ignore,
            limit,
            json,
        } => cmd_diff(
            source,
            destination,
            mode.into(),
            compare.into(),
            !no_moves,
            encrypted,
            respect_ignore_files,
            empty_dirs,
            symlinks.into(),
            ignore,
            limit,
            json,
        ),
        Commands::Run {
            profile,
            profiles,
            all_online,
            source,
            dest,
            mode,
            compare,
            permanent_delete,
            verify,
            archive,
            no_moves,
            respect_ignore_files,
            empty_dirs,
            symlinks,
            throttle,
            workers,
            encrypt_passphrase,
            passphrase_env,
            passphrase_file,
            passphrase_prompt,
            pre_hook,
            post_hook,
            eject_after,
            ignore,
            json,
        } => {
            let resolved_pass = match resolve_cli_passphrase(
                encrypt_passphrase,
                passphrase_env,
                passphrase_file,
                passphrase_prompt,
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::FAILURE;
                }
            };

            if all_online || profiles.is_some() {
                let all_saved = match load_profiles(&default_profiles_path()) {
                    Ok(p) => p,
                    Err(e) => {
                        eprintln!("Failed to load profiles: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                let drives = list_mounted_drives();
                let target_names: Vec<String> = if let Some(csv) = profiles {
                    csv.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                } else {
                    all_saved
                        .iter()
                        .filter(|p| resolve_profile(p, &drives).drive_online)
                        .map(|p| p.id.clone())
                        .collect()
                };

                if target_names.is_empty() {
                    println!("No online profiles to run.");
                    return ExitCode::SUCCESS;
                }

                let mut any_failed = false;
                for target in target_names {
                    if !json {
                        println!("=== Running profile: {target} ===");
                    }
                    let rc = run_single_sync(
                        Some(target),
                        None,
                        None,
                        mode,
                        compare,
                        permanent_delete,
                        verify,
                        archive,
                        no_moves,
                        respect_ignore_files,
                        empty_dirs,
                        symlinks,
                        throttle,
                        workers,
                        resolved_pass.clone(),
                        pre_hook.clone(),
                        post_hook.clone(),
                        false,
                        ignore.clone(),
                        json,
                    );
                    if rc != ExitCode::SUCCESS {
                        any_failed = true;
                    }
                }
                return if any_failed {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                };
            }

            run_single_sync(
                profile,
                source,
                dest,
                mode,
                compare,
                permanent_delete,
                verify,
                archive,
                no_moves,
                respect_ignore_files,
                empty_dirs,
                symlinks,
                throttle,
                workers,
                resolved_pass,
                pre_hook,
                post_hook,
                eject_after,
                ignore,
                json,
            )
        }
        Commands::Search {
            query,
            drive,
            limit,
            json,
        } => cmd_search(query, drive, limit, json),
        Commands::Index { mount_point } => cmd_index(mount_point),
        Commands::Verify {
            mount_point,
            seed_hashes,
            json,
        } => cmd_verify(mount_point, seed_hashes, json),
        Commands::Decrypt {
            input,
            output_dir,
            passphrase,
            passphrase_env,
            passphrase_file,
            passphrase_prompt,
        } => {
            let resolved_pass = match resolve_cli_passphrase(
                passphrase,
                passphrase_env,
                passphrase_file,
                passphrase_prompt,
            ) {
                Ok(Some(p)) if !p.is_empty() => p,
                Ok(_) => {
                    eprintln!("Provide a passphrase via --passphrase-env, --passphrase-file, or --passphrase-prompt.");
                    return ExitCode::FAILURE;
                }
                Err(e) => {
                    eprintln!("Error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            cmd_decrypt(input, output_dir, resolved_pass)
        }
    }
}
