use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::ignore::{load_ignore_file_patterns, IgnoreMatcher};
use crate::models::{
    CoreError, ScanPhase, ScanProgressEvent, ScanWarning, SymlinkPolicy, WarningKind,
};

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    pub respect_ignore_files: bool,
    pub collect_empty_dirs: bool,
    pub symlink_policy: SymlinkPolicy,
}

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub relative_path: String,
    pub file_name: String,
    pub size: u64,
    pub mtime: i64,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
    pub blake3_hash: Option<String>,
}

#[derive(Debug, Default)]
pub struct ScanSideOutput {
    pub files: HashMap<String, ScannedFile>,
    pub empty_dirs: Vec<String>,
    pub warnings: Vec<ScanWarning>,
}

pub fn scan_directory<F>(
    root: &Path,
    ignore: &IgnoreMatcher,
    phase: ScanPhase,
    cancel_flag: &AtomicBool,
    on_progress: &mut F,
) -> Result<ScanSideOutput, CoreError>
where
    F: FnMut(ScanProgressEvent),
{
    scan_directory_with_options(
        root,
        ignore,
        &ScanOptions::default(),
        phase,
        cancel_flag,
        on_progress,
    )
}

pub fn scan_directory_with_options<F>(
    root: &Path,
    base_ignore: &IgnoreMatcher,
    options: &ScanOptions,
    phase: ScanPhase,
    cancel_flag: &AtomicBool,
    on_progress: &mut F,
) -> Result<ScanSideOutput, CoreError>
where
    F: FnMut(ScanProgressEvent),
{
    // If respect_ignore_files is enabled, collect `.brosyncignore` / `.gitignore` patterns from root and subdirs.
    let dynamic_ignore: Option<IgnoreMatcher> = if options.respect_ignore_files {
        let mut extra_patterns = load_ignore_file_patterns(root, "");
        for entry in WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                match e.path().strip_prefix(root) {
                    Ok(rel) => !base_ignore.is_ignored(rel),
                    Err(_) => true,
                }
            })
            .flatten()
        {
            if entry.depth() > 0 && entry.file_type().is_dir() {
                if let Ok(rel) = entry.path().strip_prefix(root) {
                    let prefix = rel.to_string_lossy().replace('\\', "/");
                    extra_patterns.extend(load_ignore_file_patterns(entry.path(), &prefix));
                }
            }
        }
        if extra_patterns.is_empty() {
            None
        } else {
            // Best effort: skip malformed lines if any by building valid patterns only
            let mut valid = Vec::with_capacity(extra_patterns.len());
            for pat in extra_patterns {
                if IgnoreMatcher::from_patterns(std::slice::from_ref(&pat), false).is_ok() {
                    valid.push(pat);
                }
            }
            IgnoreMatcher::from_patterns(&valid, false).ok()
        }
    } else {
        None
    };

    let is_ignored_path = |rel: &Path| -> bool {
        if base_ignore.is_ignored(rel) {
            return true;
        }
        if let Some(dyn_ign) = &dynamic_ignore {
            if dyn_ign.is_ignored(rel) {
                return true;
            }
        }
        false
    };

    let mut output = ScanSideOutput::default();
    let mut last_emit = Instant::now();
    let mut files_scanned: usize = 0;
    let mut seen_dirs: Vec<String> = Vec::new();
    let mut non_empty_dirs: HashSet<String> = HashSet::new();

    let walker = WalkDir::new(root)
        .follow_links(options.symlink_policy == SymlinkPolicy::Follow)
        .into_iter();

    for entry_res in walker.filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        match entry.path().strip_prefix(root) {
            Ok(rel) => !is_ignored_path(rel),
            Err(_) => true,
        }
    }) {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }

        let entry = match entry_res {
            Ok(e) => e,
            Err(err) => {
                let rel = err
                    .path()
                    .and_then(|p| p.strip_prefix(root).ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.display().to_string());
                output.warnings.push(ScanWarning {
                    kind: WarningKind::Unreadable,
                    relative_path: rel,
                    message: format!("Unreadable entry: {err}"),
                });
                continue;
            }
        };

        if entry.depth() == 0 {
            continue;
        }

        let Ok(rel_path) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel_str = rel_path.to_string_lossy().replace('\\', "/");
        let file_type = entry.file_type();

        if file_type.is_symlink() {
            match options.symlink_policy {
                SymlinkPolicy::Skip => {
                    output.warnings.push(ScanWarning {
                        kind: WarningKind::SymlinkSkipped,
                        relative_path: rel_str,
                        message: "Symbolic link skipped (symlinks are not followed for safety)"
                            .to_string(),
                    });
                    continue;
                }
                SymlinkPolicy::Preserve => {
                    let target = fs::read_link(entry.path())
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned());
                    let sym_meta = fs::symlink_metadata(entry.path()).ok();
                    let mtime = sym_meta
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let size = target.as_ref().map(|t| t.len() as u64).unwrap_or(0);
                    let file_name = entry.file_name().to_string_lossy().into_owned();
                    output.files.insert(
                        rel_str.clone(),
                        ScannedFile {
                            relative_path: rel_str.clone(),
                            file_name,
                            size,
                            mtime,
                            is_symlink: true,
                            symlink_target: target,
                            blake3_hash: None,
                        },
                    );
                    if options.collect_empty_dirs {
                        mark_ancestors_non_empty(&rel_str, &mut non_empty_dirs);
                    }
                    files_scanned += 1;
                    continue;
                }
                SymlinkPolicy::Follow => {
                    // Handled by WalkDir::follow_links(true); if still reported as symlink, target was broken.
                    output.warnings.push(ScanWarning {
                        kind: WarningKind::Unreadable,
                        relative_path: rel_str,
                        message: "Broken symbolic link skipped".to_string(),
                    });
                    continue;
                }
            }
        }

        if file_type.is_dir() {
            if options.collect_empty_dirs {
                seen_dirs.push(rel_str.clone());
                mark_ancestors_non_empty(&rel_str, &mut non_empty_dirs);
            }
            continue;
        }

        // Explicitly skip non-regular special files (FIFOs, Unix sockets, device nodes)
        if !file_type.is_file() {
            output.warnings.push(ScanWarning {
                kind: WarningKind::SpecialFileSkipped,
                relative_path: rel_str,
                message: "Special non-regular file (FIFO/socket/device) skipped".to_string(),
            });
            continue;
        }

        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(err) => {
                output.warnings.push(ScanWarning {
                    kind: WarningKind::Unreadable,
                    relative_path: rel_str,
                    message: format!("Cannot read metadata: {err}"),
                });
                continue;
            }
        };

        let mtime = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        let file_name = entry.file_name().to_string_lossy().into_owned();
        let scanned = ScannedFile {
            relative_path: rel_str.clone(),
            file_name,
            size: metadata.len(),
            mtime,
            is_symlink: false,
            symlink_target: None,
            blake3_hash: None,
        };

        output.files.insert(rel_str.clone(), scanned);
        if options.collect_empty_dirs {
            mark_ancestors_non_empty(&rel_str, &mut non_empty_dirs);
        }
        files_scanned += 1;

        if files_scanned % 250 == 0 || last_emit.elapsed().as_millis() >= 60 {
            on_progress(ScanProgressEvent {
                phase,
                files_scanned,
                current_path: rel_str,
            });
            last_emit = Instant::now();
        }
    }

    if options.collect_empty_dirs {
        output.empty_dirs = seen_dirs
            .into_iter()
            .filter(|d| !non_empty_dirs.contains(d))
            .collect();
        output.empty_dirs.sort();
    }

    on_progress(ScanProgressEvent {
        phase,
        files_scanned,
        current_path: String::new(),
    });

    Ok(output)
}

fn mark_ancestors_non_empty(rel: &str, non_empty: &mut HashSet<String>) {
    let mut cur = rel;
    while let Some((parent, _)) = cur.rsplit_once('/') {
        if parent.is_empty() {
            break;
        }
        if !non_empty.insert(parent.to_string()) {
            break;
        }
        cur = parent;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::tempdir;

    #[test]
    fn skips_symlinks_and_ignored_dirs() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("keep.txt"), b"hello").unwrap();
        fs::create_dir(dir.path().join("node_modules")).unwrap();
        fs::write(dir.path().join("node_modules/ignored.js"), b"x").unwrap();
        symlink(dir.path().join("keep.txt"), dir.path().join("link.txt")).unwrap();

        let ignore = IgnoreMatcher::from_patterns(&[], true).unwrap();
        let cancel = AtomicBool::new(false);
        let out = scan_directory(
            dir.path(),
            &ignore,
            ScanPhase::ScanningSource,
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        assert_eq!(out.files.len(), 1);
        assert!(out.files.contains_key("keep.txt"));
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.warnings[0].kind, WarningKind::SymlinkSkipped);
    }

    #[test]
    fn respects_brosyncignore_and_collects_empty_dirs_and_preserves_symlinks() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(".brosyncignore"), "*.secret\nignored_dir/\n").unwrap();
        fs::write(dir.path().join("keep.txt"), b"hello").unwrap();
        fs::write(dir.path().join("private.secret"), b"nope").unwrap();
        fs::create_dir_all(dir.path().join("ignored_dir")).unwrap();
        fs::write(dir.path().join("ignored_dir/a.txt"), b"x").unwrap();
        fs::create_dir_all(dir.path().join("empty_folder/leaf")).unwrap();
        symlink(dir.path().join("keep.txt"), dir.path().join("link.txt")).unwrap();

        let ignore = IgnoreMatcher::from_patterns(&[], true).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ScanOptions {
            respect_ignore_files: true,
            collect_empty_dirs: true,
            symlink_policy: SymlinkPolicy::Preserve,
        };
        let out = scan_directory_with_options(
            dir.path(),
            &ignore,
            &opts,
            ScanPhase::ScanningSource,
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        assert!(out.files.contains_key("keep.txt"));
        assert!(!out.files.contains_key("private.secret"));
        assert!(!out.files.contains_key("ignored_dir/a.txt"));
        assert!(out.files.get("link.txt").map(|f| f.is_symlink).unwrap_or(false));
        assert_eq!(out.empty_dirs, vec!["empty_folder/leaf".to_string()]);
    }

    #[test]
    fn skips_fifo_without_hanging() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("normal.txt"), b"ok").unwrap();

        let fifo_path = dir.path().join("test.fifo");
        let c_fifo = std::ffi::CString::new(fifo_path.to_string_lossy().as_bytes()).unwrap();
        let rc = unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) };
        assert_eq!(rc, 0, "mkfifo failed");

        let ignore = IgnoreMatcher::from_patterns(&[], true).unwrap();
        let cancel = AtomicBool::new(false);
        let out = scan_directory(
            dir.path(),
            &ignore,
            ScanPhase::ScanningSource,
            &cancel,
            &mut |_| {},
        )
        .unwrap();

        assert_eq!(out.files.len(), 1);
        assert!(out.files.contains_key("normal.txt"));
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.warnings[0].kind, WarningKind::SpecialFileSkipped);
    }
}
