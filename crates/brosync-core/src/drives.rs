use std::collections::HashMap;
#[cfg(unix)]
use std::ffi::CString;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

use crate::models::{CoreError, DeviceKind, DiskSpace, DriveInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountEntry {
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
}

const IGNORED_FS_TYPES: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "securityfs",
    "debugfs",
    "tracefs",
    "configfs",
    "fusectl",
    "mqueue",
    "hugetlbfs",
    "autofs",
    "squashfs",
    "overlay",
    "efivarfs",
    "binfmt_misc",
    "ramfs",
    "nsfs",
    "bpf",
    "rpc_pipefs",
    "portal",
];

/// Decode Linux `/proc/mounts` octal escape sequences such as `\040` (space), `\011` (tab), `\012` (LF), `\134` (`\`).
pub fn decode_mount_octal(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let d1 = bytes[i + 1];
            let d2 = bytes[i + 2];
            let d3 = bytes[i + 3];
            if (b'0'..=b'7').contains(&d1)
                && (b'0'..=b'7').contains(&d2)
                && (b'0'..=b'7').contains(&d3)
            {
                let val = ((d1 - b'0') << 6) | ((d2 - b'0') << 3) | (d3 - b'0');
                out.push(val);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_proc_mounts(contents: &str) -> Vec<MountEntry> {
    let mut mounts = Vec::new();
    for line in contents.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(mp), Some(fs_type)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        mounts.push(MountEntry {
            device: decode_mount_octal(dev),
            mount_point: decode_mount_octal(mp),
            fs_type: fs_type.to_string(),
        });
    }
    mounts
}

pub fn is_mtp_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s.contains("/gvfs/mtp:")
}

pub fn read_system_mounts() -> Vec<MountEntry> {
    match fs::read_to_string("/proc/mounts") {
        Ok(contents) => parse_proc_mounts(&contents),
        Err(_) => Vec::new(),
    }
}

pub fn resolve_mount_for_path(path: &Path) -> Option<MountEntry> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let target_str = canonical.to_string_lossy();
    let mounts = read_system_mounts();

    mounts
        .into_iter()
        .filter(|m| {
            if m.mount_point == "/" {
                true
            } else {
                target_str == m.mount_point
                    || target_str.starts_with(&format!("{}/", m.mount_point))
            }
        })
        .max_by_key(|m| m.mount_point.len())
}

#[cfg(unix)]
pub fn get_disk_space(path: &Path) -> Result<DiskSpace, CoreError> {
    if !path.exists() {
        return Err(CoreError::PathNotFound(path.display().to_string()));
    }

    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| CoreError::Other("Path contains invalid NUL byte".to_string()))?;

    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };

    let fs_type = if is_mtp_path(path) {
        "mtp".to_string()
    } else {
        resolve_mount_for_path(path)
            .map(|m| m.fs_type)
            .unwrap_or_else(|| "unknown".to_string())
    };

    if rc != 0 {
        if is_mtp_path(path) {
            return Ok(DiskSpace {
                total_bytes: 0,
                free_bytes: 0,
                fs_type,
            });
        }
        return Err(CoreError::Io(std::io::Error::last_os_error()));
    }

    #[allow(clippy::unnecessary_cast)]
    let frag_size = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    #[allow(clippy::unnecessary_cast)]
    let total_bytes = (stat.f_blocks as u64).saturating_mul(frag_size);
    #[allow(clippy::unnecessary_cast)]
    let free_bytes = (stat.f_bavail as u64).saturating_mul(frag_size);

    Ok(DiskSpace {
        total_bytes,
        free_bytes,
        fs_type,
    })
}

#[cfg(not(unix))]
pub fn get_disk_space(path: &Path) -> Result<DiskSpace, CoreError> {
    if !path.exists() {
        return Err(CoreError::PathNotFound(path.display().to_string()));
    }
    Ok(DiskSpace {
        total_bytes: 0,
        free_bytes: 0,
        fs_type: "unknown".to_string(),
    })
}

fn base_block_device(device: &str) -> Option<&str> {
    if !device.starts_with("/dev/") {
        return None;
    }
    let dev_name = device.trim_start_matches("/dev/");
    let base_dev = if dev_name.starts_with("nvme") || dev_name.starts_with("mmcblk") {
        dev_name.rsplit_once('p').map(|(b, _)| b).unwrap_or(dev_name)
    } else {
        dev_name.trim_end_matches(|c: char| c.is_ascii_digit())
    };
    if base_dev.is_empty() {
        None
    } else {
        Some(base_dev)
    }
}

fn is_block_device_removable(device: &str) -> bool {
    let Some(base_dev) = base_block_device(device) else {
        return false;
    };
    let removable_path = format!("/sys/block/{base_dev}/removable");
    fs::read_to_string(removable_path)
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

fn read_block_device_serial(device: &str) -> Option<String> {
    let base_dev = base_block_device(device)?;
    let candidates = [
        format!("/sys/block/{base_dev}/device/serial"),
        format!("/sys/block/{base_dev}/device/wwid"),
    ];
    for p in candidates {
        if let Ok(raw) = fs::read_to_string(&p) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Detect whether a Linux block device is a rotational mechanical HDD (`Some(true)`) or SSD/NVMe/flash (`Some(false)`).
fn read_block_device_rotational(device: &str) -> Option<bool> {
    let base_dev = base_block_device(device)?;
    let path = format!("/sys/block/{base_dev}/queue/rotational");
    match fs::read_to_string(path).ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Build a mapping of canonical block device paths (e.g. `/dev/sdb1`) to stable partition UUIDs from `/dev/disk/by-uuid`.
pub fn read_device_uuid_map() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir("/dev/disk/by-uuid") else {
        return map;
    };
    for entry in entries.flatten() {
        let uuid = entry.file_name().to_string_lossy().into_owned();
        if let Ok(target) = fs::canonicalize(entry.path()) {
            map.insert(target.to_string_lossy().into_owned(), uuid);
        }
    }
    map
}

fn prettify_mtp_host_name(dir_name: &str) -> String {
    let raw = dir_name.strip_prefix("mtp:host=").unwrap_or(dir_name);
    let decoded = percent_decode(raw);
    let cleaned = decoded.replace('_', " ");
    if cleaned.trim().is_empty() {
        "Android Phone".to_string()
    } else {
        cleaned.trim().to_string()
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(target_os = "linux")]
fn discover_android_mtp_devices() -> Vec<DriveInfo> {
    let mut devices = Vec::new();
    let uid = unsafe { libc::geteuid() };
    let gvfs_root = PathBuf::from(format!("/run/user/{uid}/gvfs"));
    let Ok(entries) = fs::read_dir(&gvfs_root) else {
        return devices;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("mtp:") {
            continue;
        }
        let mtp_root = entry.path();
        let phone_label = prettify_mtp_host_name(&name);
        // Use stable MTP host identifier as a pseudo-UUID so profiles can recognize the phone
        let mtp_id = format!("mtp:{name}");

        let mut storage_roots = Vec::new();
        if let Ok(children) = fs::read_dir(&mtp_root) {
            for child in children.flatten() {
                if child.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    storage_roots.push(child.path());
                }
            }
        }

        if storage_roots.is_empty() {
            let space = get_disk_space(&mtp_root).ok();
            devices.push(DriveInfo {
                name: phone_label,
                mount_point: mtp_root.to_string_lossy().into_owned(),
                fs_type: "mtp".to_string(),
                total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
                free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
                is_removable: true,
                kind: DeviceKind::AndroidMtp,
                uuid: Some(mtp_id),
                serial: None,
                is_rotational: Some(false),
            });
        } else {
            for root in storage_roots {
                let sub_label = root
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let space = get_disk_space(&root).ok();
                devices.push(DriveInfo {
                    name: format!("{phone_label} ({sub_label})"),
                    mount_point: root.to_string_lossy().into_owned(),
                    fs_type: "mtp".to_string(),
                    total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
                    free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
                    is_removable: true,
                    kind: DeviceKind::AndroidMtp,
                    uuid: Some(format!("{mtp_id}/{sub_label}")),
                    serial: None,
                    is_rotational: Some(false),
                });
            }
        }
    }

    devices
}

#[cfg(not(target_os = "linux"))]
fn discover_android_mtp_devices() -> Vec<DriveInfo> {
    Vec::new()
}

pub fn list_mounted_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    let mut seen_mounts = std::collections::HashSet::new();
    let uuid_map = read_device_uuid_map();

    for m in read_system_mounts() {
        if IGNORED_FS_TYPES.contains(&m.fs_type.as_str()) {
            continue;
        }
        if m.mount_point == "/" || m.mount_point.starts_with("/boot") || m.mount_point.starts_with("/snap") {
            continue;
        }

        let is_media_path = m.mount_point.starts_with("/media/")
            || m.mount_point.starts_with("/run/media/")
            || m.mount_point.starts_with("/mnt/");
        let is_removable = is_block_device_removable(&m.device);

        if !is_media_path && !is_removable {
            continue;
        }
        if !seen_mounts.insert(m.mount_point.clone()) {
            continue;
        }

        let mp_path = Path::new(&m.mount_point);
        let Ok(space) = get_disk_space(mp_path) else {
            continue;
        };

        let name = mp_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| m.mount_point.clone());

        let canonical_dev = fs::canonicalize(&m.device)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| m.device.clone());
        let uuid = uuid_map
            .get(&canonical_dev)
            .or_else(|| uuid_map.get(&m.device))
            .cloned();
        let serial = read_block_device_serial(&canonical_dev);
        let is_rotational = read_block_device_rotational(&canonical_dev);

        drives.push(DriveInfo {
            name,
            mount_point: m.mount_point,
            fs_type: m.fs_type,
            total_bytes: space.total_bytes,
            free_bytes: space.free_bytes,
            is_removable: is_removable || is_media_path,
            kind: DeviceKind::ExternalDrive,
            uuid,
            serial,
            is_rotational,
        });
    }

    drives.extend(discover_android_mtp_devices());
    drives.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    drives
}

/// Find the mounted drive containing `path` (if any) and return `(drive, relative_subdir)`.
pub fn split_path_into_drive_and_relative(
    path: &str,
    drives: &[DriveInfo],
) -> Option<(DriveInfo, String)> {
    let target = Path::new(path);
    let best = drives
        .iter()
        .filter(|d| {
            let mp = Path::new(&d.mount_point);
            target == mp || target.starts_with(mp)
        })
        .max_by_key(|d| d.mount_point.len())?;

    let rel = target
        .strip_prefix(&best.mount_point)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    Some((best.clone(), rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_proc_mounts_octal_escapes() {
        assert_eq!(
            decode_mount_octal("/media/user/My\\040Passport\\0402TB"),
            "/media/user/My Passport 2TB"
        );
        assert_eq!(decode_mount_octal("foo\\011bar\\134baz"), "foo\tbar\\baz");
    }

    #[test]
    fn parses_proc_mounts_with_spaces() {
        let sample = "\
/dev/sda1 / ext4 rw,relatime 0 0
/dev/sdb1 /media/user/WD\\040Elements\\0402TB exfat rw,nosuid,nodev 0 0
tmpfs /run tmpfs rw 0 0
";
        let entries = parse_proc_mounts(sample);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1].mount_point, "/media/user/WD Elements 2TB");
        assert_eq!(entries[1].fs_type, "exfat");
    }

    #[test]
    fn detects_mtp_paths_and_prettifies_label() {
        assert!(is_mtp_path(Path::new(
            "/run/user/1000/gvfs/mtp:host=SAMSUNG_Android_R58N/Internal shared storage/DCIM"
        )));
        assert!(!is_mtp_path(Path::new("/media/user/WD_2TB")));
        assert_eq!(
            prettify_mtp_host_name("mtp:host=Google_Pixel_8_%5B123%5D"),
            "Google Pixel 8 [123]"
        );
    }

    #[test]
    fn splits_destination_into_drive_and_relative_dir() {
        let drives = vec![DriveInfo {
            name: "WD_2TB".to_string(),
            mount_point: "/media/user/WD_2TB".to_string(),
            fs_type: "exfat".to_string(),
            total_bytes: 2_000_000_000_000,
            free_bytes: 1_000_000_000_000,
            is_removable: true,
            kind: DeviceKind::ExternalDrive,
            uuid: Some("ABCD-1234".to_string()),
            serial: Some("WX123".to_string()),
            is_rotational: Some(true),
        }];

        let (drive, rel) =
            split_path_into_drive_and_relative("/media/user/WD_2TB/Backups/Photos", &drives)
                .unwrap();
        assert_eq!(drive.uuid.as_deref(), Some("ABCD-1234"));
        assert_eq!(rel, "Backups/Photos");
    }
}
