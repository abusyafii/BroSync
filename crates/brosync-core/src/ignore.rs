use std::fs;
use std::path::Path;

use globset::{Glob, GlobSet, GlobSetBuilder};

use crate::models::{CoreError, IgnorePreset};

pub const DEFAULT_IGNORE_PATTERNS: &[&str] = &[
    ".git",
    "node_modules",
    ".DS_Store",
    "Thumbs.db",
    ".Trash-*",
    "$RECYCLE.BIN",
    ".brosync.*.tmp",
    ".brosync.*.part",
    ".brosync.*.resume.json",
    ".brosync.vault.check",
    "BroSync Archive",
];

pub fn built_in_ignore_presets() -> Vec<IgnorePreset> {
    vec![
        IgnorePreset {
            id: "developer".to_string(),
            label: "Developer / Build Artifacts".to_string(),
            description: "Rust, JS/TS, Python, and build output caches".to_string(),
            patterns: vec![
                "target".to_string(),
                "dist".to_string(),
                "build".to_string(),
                ".next".to_string(),
                ".nuxt".to_string(),
                ".venv".to_string(),
                "__pycache__".to_string(),
                "*.pyc".to_string(),
                ".cache".to_string(),
            ],
        },
        IgnorePreset {
            id: "os-junk".to_string(),
            label: "OS & Editor Junk".to_string(),
            description: "Swap files, macOS Spotlight, and Windows desktop.ini".to_string(),
            patterns: vec![
                "*.swp".to_string(),
                "*~".to_string(),
                "desktop.ini".to_string(),
                ".Spotlight-V100".to_string(),
                ".fseventsd".to_string(),
                "*.tmp".to_string(),
            ],
        },
        IgnorePreset {
            id: "media-cache".to_string(),
            label: "Temp & Media Cache".to_string(),
            description: "Temporary backups, thumbnails, and preview caches".to_string(),
            patterns: vec![
                "*.bak".to_string(),
                "*.log".to_string(),
                "Cache".to_string(),
                "Thumbnails".to_string(),
                ".thumbnails".to_string(),
            ],
        },
    ]
}

/// Parse ignore patterns from `.brosyncignore` and `.gitignore` inside `dir`, scoped by `rel_prefix`.
pub fn load_ignore_file_patterns(dir: &Path, rel_prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    for file_name in [".brosyncignore", ".gitignore"] {
        let p = dir.join(file_name);
        let Ok(contents) = fs::read_to_string(&p) else {
            continue;
        };
        for raw_line in contents.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                continue;
            }
            let cleaned = trimmed.trim_start_matches('/').trim_end_matches('/');
            if cleaned.is_empty() {
                continue;
            }
            if rel_prefix.is_empty() {
                out.push(cleaned.to_string());
            } else {
                out.push(format!("{rel_prefix}/{cleaned}"));
                if !cleaned.contains('/') {
                    out.push(format!("{rel_prefix}/**/{cleaned}"));
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct IgnoreMatcher {
    name_globs: GlobSet,
    path_globs: GlobSet,
}

impl IgnoreMatcher {
    pub fn from_patterns(custom_patterns: &[String], include_defaults: bool) -> Result<Self, CoreError> {
        let mut name_builder = GlobSetBuilder::new();
        let mut path_builder = GlobSetBuilder::new();

        let mut add_pattern = |raw: &str| -> Result<(), CoreError> {
            let trimmed = raw.trim().trim_end_matches('/');
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return Ok(());
            }

            if trimmed.contains('/') {
                let glob = Glob::new(trimmed).map_err(|source| CoreError::InvalidIgnorePattern {
                    pattern: trimmed.to_string(),
                    source,
                })?;
                path_builder.add(glob);
            } else {
                let glob = Glob::new(trimmed).map_err(|source| CoreError::InvalidIgnorePattern {
                    pattern: trimmed.to_string(),
                    source,
                })?;
                name_builder.add(glob);
            }
            Ok(())
        };

        if include_defaults {
            for pattern in DEFAULT_IGNORE_PATTERNS {
                add_pattern(pattern)?;
            }
        }

        for pattern in custom_patterns {
            add_pattern(pattern)?;
        }

        let name_globs = name_builder
            .build()
            .map_err(|e| CoreError::Other(format!("Failed to build name ignore globs: {e}")))?;
        let path_globs = path_builder
            .build()
            .map_err(|e| CoreError::Other(format!("Failed to build path ignore globs: {e}")))?;

        Ok(Self {
            name_globs,
            path_globs,
        })
    }

    pub fn is_ignored(&self, relative_path: &Path) -> bool {
        if self.path_globs.is_match(relative_path) {
            return true;
        }
        for component in relative_path.components() {
            if let std::path::Component::Normal(name) = component {
                if self.name_globs.is_match(name) {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules_match_brosync_temp_and_archive() {
        let matcher = IgnoreMatcher::from_patterns(&[], true).unwrap();

        assert!(matcher.is_ignored(Path::new(".brosync.photo.jpg.tmp")));
        assert!(matcher.is_ignored(Path::new("nested/.brosync.video.mp4.tmp")));
        assert!(matcher.is_ignored(Path::new(".brosync.archive.zip.part")));
        assert!(matcher.is_ignored(Path::new(".brosync.archive.zip.resume.json")));
        assert!(matcher.is_ignored(Path::new("BroSync Archive/2026-01-01/doc.txt")));
        assert!(matcher.is_ignored(Path::new("project/node_modules/pkg/index.js")));
        assert!(matcher.is_ignored(Path::new(".git/HEAD")));
        assert!(matcher.is_ignored(Path::new(".Trash-1000/file.txt")));

        assert!(!matcher.is_ignored(Path::new("photos/holiday.jpg")));
        assert!(!matcher.is_ignored(Path::new("notes/brosync.txt")));
    }

    #[test]
    fn custom_path_and_name_patterns_work() {
        let custom = vec!["*.log".to_string(), "dist/cache/*".to_string()];
        let matcher = IgnoreMatcher::from_patterns(&custom, true).unwrap();

        assert!(matcher.is_ignored(Path::new("debug.log")));
        assert!(matcher.is_ignored(Path::new("sub/app.log")));
        assert!(matcher.is_ignored(Path::new("dist/cache/chunk.js")));
        assert!(!matcher.is_ignored(Path::new("dist/app.js")));
    }
}
