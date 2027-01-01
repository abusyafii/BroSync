use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use walkdir::WalkDir;

use crate::ignore::IgnoreMatcher;
use crate::models::{CoreError, ScanPhase, ScanProgressEvent, ScanWarning, WarningKind};

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub relative_path: String,
    pub file_name: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Default)]
pub struct ScanSideOutput {
    pub files: HashMap<String, ScannedFile>,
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
    let mut output = ScanSideOutput::default();
    let mut last_emit = Instant::now();
    let mut files_scanned: usize = 0;

    let walker = WalkDir::new(root).follow_links(false).into_iter();
    for entry_res in walker.filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        match entry.path().strip_prefix(root) {
            Ok(rel) => !ignore.is_ignored(rel),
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
            output.warnings.push(ScanWarning {
                kind: WarningKind::SymlinkSkipped,
                relative_path: rel_str,
                message: "Symbolic link skipped (symlinks are not followed for safety)".to_string(),
            });
            continue;
        }

        if file_type.is_dir() {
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
        };

        output.files.insert(rel_str.clone(), scanned);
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

    on_progress(ScanProgressEvent {
        phase,
        files_scanned,
        current_path: String::new(),
    });

    Ok(output)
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
