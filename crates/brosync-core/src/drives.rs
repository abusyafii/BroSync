use std::collections::HashMap;
#[cfg(unix)]
use std::ffi::CString;
use std::fs;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::process::Command;

use crate::models::{CoreError, DeviceKind, DiskSpace, DriveInfo, EjectResult};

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

pub fn is_network_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if s.contains("/gvfs/smb-share:")
        || s.contains("/gvfs/sftp:")
        || s.contains("/gvfs/dav:")
        || s.contains("/gvfs/dav+sd:")
        || s.contains("/gvfs/ftp:")
    {
        return true;
    }
    if let Some(m) = resolve_mount_for_path(path) {
        return is_network_fs_type(&m.fs_type);
    }
    false
}

fn is_network_fs_type(fs_type: &str) -> bool {
    matches!(
        fs_type.to_lowercase().as_str(),
        "cifs" | "smb3" | "nfs" | "nfs4" | "fuse.sshfs" | "sshfs" | "fuse.rclone" | "davfs"
    )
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

#[cfg(target_os = "windows")]
pub fn get_disk_space(path: &Path) -> Result<DiskSpace, CoreError> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
        fn GetVolumeInformationW(
            lp_root_path_name: *const u16,
            lp_volume_name_buffer: *mut u16,
            n_volume_name_size: u32,
            lp_volume_serial_number: *mut u32,
            lp_maximum_component_length: *mut u32,
            lp_file_system_flags: *mut u32,
            lp_file_system_name_buffer: *mut u16,
            n_file_system_name_size: u32,
        ) -> i32;
    }

    if !path.exists() {
        return Err(CoreError::PathNotFound(path.display().to_string()));
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut avail: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };

    let mut fs_type = "ntfs".to_string();
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next() {
        let root_str = format!("{}\\", prefix.as_os_str().to_string_lossy());
        let root_wide: Vec<u16> = std::ffi::OsStr::new(&root_str)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut fs_buf = [0u16; 64];
        let vol_ok = unsafe {
            GetVolumeInformationW(
                root_wide.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_buf.as_mut_ptr(),
                fs_buf.len() as u32,
            )
        };
        if vol_ok != 0 {
            let len = fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len());
            let s = String::from_utf16_lossy(&fs_buf[..len]).to_lowercase();
            if !s.is_empty() {
                fs_type = s;
            }
        }
    }

    Ok(DiskSpace {
        total_bytes: if ok != 0 { total } else { 0 },
        free_bytes: if ok != 0 { avail } else { 0 },
        fs_type,
    })
}

#[cfg(not(any(unix, target_os = "windows")))]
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

#[cfg(target_os = "linux")]
fn prettify_gvfs_network_name(dir_name: &str) -> (String, String) {
    let (proto, rest) = if let Some(r) = dir_name.strip_prefix("smb-share:") {
        ("smb", r)
    } else if let Some(r) = dir_name.strip_prefix("sftp:") {
        ("sftp", r)
    } else if let Some(r) = dir_name.strip_prefix("dav:") {
        ("webdav", r)
    } else if let Some(r) = dir_name.strip_prefix("dav+sd:") {
        ("webdav", r)
    } else if let Some(r) = dir_name.strip_prefix("ftp:") {
        ("ftp", r)
    } else {
        ("network", dir_name)
    };

    let mut host = String::new();
    let mut share = String::new();
    for pair in rest.split(',') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = percent_decode(v);
            match k {
                "server" | "host" => host = decoded,
                "share" => share = decoded,
                _ => {}
            }
        }
    }
    let label = match (host.is_empty(), share.is_empty()) {
        (false, false) => format!("{share} ({host})"),
        (false, true) => host,
        _ => percent_decode(rest),
    };
    (label, proto.to_string())
}

#[cfg(target_os = "linux")]
fn discover_gvfs_network_shares() -> Vec<DriveInfo> {
    let mut shares = Vec::new();
    let uid = unsafe { libc::geteuid() };
    let gvfs_root = PathBuf::from(format!("/run/user/{uid}/gvfs"));
    let Ok(entries) = fs::read_dir(&gvfs_root) else {
        return shares;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_net = name.starts_with("smb-share:")
            || name.starts_with("sftp:")
            || name.starts_with("dav:")
            || name.starts_with("dav+sd:")
            || name.starts_with("ftp:");
        if !is_net {
            continue;
        }
        let mount_path = entry.path();
        if !mount_path.is_dir() {
            continue;
        }
        let (label, proto) = prettify_gvfs_network_name(&name);
        let space = get_disk_space(&mount_path).ok();
        shares.push(DriveInfo {
            name: label,
            mount_point: mount_path.to_string_lossy().into_owned(),
            fs_type: proto,
            total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
            free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
            is_removable: true,
            kind: DeviceKind::NetworkShare,
            uuid: Some(format!("net:{name}")),
            serial: None,
            is_rotational: None,
        });
    }
    shares
}

#[cfg(target_os = "macos")]
fn list_macos_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    let Ok(entries) = fs::read_dir("/Volumes") else {
        return drives;
    };
    for entry in entries.flatten() {
        let mp = entry.path();
        if !mp.is_dir() {
            continue;
        }
        // Skip symlinks pointing to `/` (Macintosh HD root alias)
        if fs::canonicalize(&mp)
            .map(|c| c == Path::new("/"))
            .unwrap_or(false)
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let mp_str = mp.to_string_lossy().into_owned();
        let space = get_disk_space(&mp).ok();

        let mut uuid: Option<String> = None;
        let mut fs_type = "apfs".to_string();
        let mut is_rotational: Option<bool> = None;
        let mut is_network = false;

        if let Ok(out) = Command::new("diskutil").args(["info", &mp_str]).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        match key {
                            "Volume UUID" if !val.is_empty() => uuid = Some(val.to_string()),
                            "File System Personality" | "Type (Bundle)" if !val.is_empty() => {
                                fs_type = val.to_lowercase();
                                if fs_type.contains("smb") || fs_type.contains("nfs") || fs_type.contains("afp") {
                                    is_network = true;
                                }
                            }
                            "Solid State" => {
                                is_rotational = Some(val.eq_ignore_ascii_case("No"));
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        drives.push(DriveInfo {
            name,
            mount_point: mp_str,
            fs_type,
            total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
            free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
            is_removable: true,
            kind: if is_network {
                DeviceKind::NetworkShare
            } else {
                DeviceKind::ExternalDrive
            },
            uuid,
            serial: None,
            is_rotational,
        });
    }
    drives.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    drives
}

#[cfg(target_os = "windows")]
fn detect_windows_rotational(letter: char) -> Option<bool> {
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 1],
    }

    #[repr(C)]
    struct DeviceSeekPenaltyDescriptor {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: *mut core::ffi::c_void,
        ) -> isize;
        fn DeviceIoControl(
            h_device: isize,
            dw_io_control_code: u32,
            lp_in_buffer: *const core::ffi::c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut core::ffi::c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: isize = -1;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;

    let vol_path = format!(r"\\.\{letter}:");
    let wide: Vec<u16> = std::ffi::OsStr::new(&vol_path)
        .encode_wide()
        .chain(Some(0))
        .collect();

    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }

    let query = StoragePropertyQuery {
        property_id: STORAGE_DEVICE_SEEK_PENALTY_PROPERTY,
        query_type: 0, // PropertyStandardQuery
        additional_parameters: [0],
    };
    let mut desc = DeviceSeekPenaltyDescriptor {
        version: 0,
        size: 0,
        incurs_seek_penalty: 0,
    };
    let mut bytes_ret: u32 = 0;

    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const StoragePropertyQuery).cast(),
            std::mem::size_of::<StoragePropertyQuery>() as u32,
            (&mut desc as *mut DeviceSeekPenaltyDescriptor).cast(),
            std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32,
            &mut bytes_ret,
            std::ptr::null_mut(),
        )
    };
    unsafe {
        CloseHandle(handle);
    }

    if ok != 0 && bytes_ret as usize >= std::mem::size_of::<DeviceSeekPenaltyDescriptor>() {
        Some(desc.incurs_seek_penalty != 0)
    } else {
        None
    }
}

/// Transparently add Windows extended-length `\\?\` prefix for paths exceeding MAX_PATH (248+ chars).
pub fn normalize_long_path(path: &Path) -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        let s = path.to_string_lossy();
        if s.len() >= 248 && !s.starts_with(r"\\?\") {
            if let Some(unc) = s.strip_prefix(r"\\") {
                return std::path::PathBuf::from(format!(r"\\?\UNC\{unc}"));
            }
            if path.is_absolute() {
                return std::path::PathBuf::from(format!(r"\\?\{s}"));
            }
        }
    }
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
fn list_windows_drives() -> Vec<DriveInfo> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
        fn GetVolumeInformationW(
            lp_root_path_name: *const u16,
            lp_volume_name_buffer: *mut u16,
            n_volume_name_size: u32,
            lp_volume_serial_number: *mut u32,
            lp_maximum_component_length: *mut u32,
            lp_file_system_flags: *mut u32,
            lp_file_system_name_buffer: *mut u16,
            n_file_system_name_size: u32,
        ) -> i32;
    }

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    const DRIVE_REMOTE: u32 = 4;

    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    let sys_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .to_uppercase();

    for i in 0..26u8 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = format!("{letter}:\\");
        if root.starts_with(&sys_drive) {
            continue;
        }
        let wide: Vec<u16> = std::ffi::OsStr::new(&root)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let dtype = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if !matches!(dtype, DRIVE_REMOVABLE | DRIVE_FIXED | DRIVE_REMOTE) {
            continue;
        }

        let mut vol_buf = [0u16; 261];
        let mut fs_buf = [0u16; 64];
        let mut serial_num: u32 = 0;
        let ok = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                vol_buf.as_mut_ptr(),
                vol_buf.len() as u32,
                &mut serial_num,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_buf.as_mut_ptr(),
                fs_buf.len() as u32,
            )
        };
        if ok == 0 {
            continue;
        }
        let vol_len = vol_buf.iter().position(|&c| c == 0).unwrap_or(vol_buf.len());
        let vol_name = String::from_utf16_lossy(&vol_buf[..vol_len]);
        let fs_len = fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len());
        let fs_type = String::from_utf16_lossy(&fs_buf[..fs_len]).to_lowercase();

        let space = get_disk_space(Path::new(&root)).ok();
        let display_name = if vol_name.trim().is_empty() {
            format!("Drive ({letter}:)")
        } else {
            format!("{} ({letter}:)", vol_name.trim())
        };
        let uuid = if serial_num != 0 {
            Some(format!("{:04X}-{:04X}", serial_num >> 16, serial_num & 0xFFFF))
        } else {
            None
        };

        drives.push(DriveInfo {
            name: display_name,
            mount_point: root,
            fs_type: if fs_type.is_empty() { "ntfs".to_string() } else { fs_type },
            total_bytes: space.as_ref().map(|s| s.total_bytes).unwrap_or(0),
            free_bytes: space.as_ref().map(|s| s.free_bytes).unwrap_or(0),
            is_removable: dtype != DRIVE_FIXED,
            kind: if dtype == DRIVE_REMOTE {
                DeviceKind::NetworkShare
            } else {
                DeviceKind::ExternalDrive
            },
            uuid,
            serial: None,
            is_rotational: if dtype == DRIVE_REMOTE {
                None
            } else {
                detect_windows_rotational(letter)
            },
        });
    }
    drives.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    drives
}

pub fn list_mounted_drives() -> Vec<DriveInfo> {
    #[cfg(target_os = "macos")]
    {
        return list_macos_drives();
    }
    #[cfg(target_os = "windows")]
    {
        return list_windows_drives();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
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
            let is_net_fs = is_network_fs_type(&m.fs_type);

            if !is_media_path && !is_removable && !is_net_fs {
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
            let uuid = if is_net_fs {
                Some(format!("net:{}", m.device))
            } else {
                uuid_map
                    .get(&canonical_dev)
                    .or_else(|| uuid_map.get(&m.device))
                    .cloned()
            };
            let serial = read_block_device_serial(&canonical_dev);
            let is_rotational = if is_net_fs {
                None
            } else {
                read_block_device_rotational(&canonical_dev)
            };

            drives.push(DriveInfo {
                name,
                mount_point: m.mount_point,
                fs_type: m.fs_type,
                total_bytes: space.total_bytes,
                free_bytes: space.free_bytes,
                is_removable: is_removable || is_media_path || is_net_fs,
                kind: if is_net_fs {
                    DeviceKind::NetworkShare
                } else {
                    DeviceKind::ExternalDrive
                },
                uuid,
                serial,
                is_rotational,
            });
        }

        drives.extend(discover_android_mtp_devices());
        #[cfg(target_os = "linux")]
        drives.extend(discover_gvfs_network_shares());
        drives.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        drives
    }
}

/// Safely flush, unmount, and (where supported) power off an external drive or GVFS mount.
pub fn safe_eject_drive(mount_point: &Path) -> Result<EjectResult, CoreError> {
    let mp_str = mount_point.to_string_lossy().into_owned();
    if !mount_point.exists() {
        return Err(CoreError::PathNotFound(mp_str));
    }

    #[cfg(target_os = "linux")]
    {
        // GVFS mounts (Android MTP / SMB / SFTP) use `gio mount -u`
        if mp_str.contains("/gvfs/") {
            let out = Command::new("gio")
                .args(["mount", "-u", &mp_str])
                .output()
                .map_err(|e| CoreError::Other(format!("Failed to invoke gio unmount: {e}")))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(CoreError::Other(format!(
                    "Failed to unmount device: {stderr}"
                )));
            }
            return Ok(EjectResult {
                unmounted: true,
                powered_off: false,
                message: "Device safely unmounted".to_string(),
            });
        }

        // Flush filesystem buffers before unmounting
        if let Ok(dir_file) = fs::File::open(mount_point) {
            use std::os::unix::io::AsRawFd;
            unsafe {
                libc::syncfs(dir_file.as_raw_fd());
            }
        }

        let Some(mount_entry) = resolve_mount_for_path(mount_point) else {
            return Err(CoreError::Other(format!(
                "Could not resolve mounted device for '{mp_str}'"
            )));
        };

        if mount_entry.mount_point == "/" {
            return Err(CoreError::Other(
                "Refusing to eject the system root filesystem".to_string(),
            ));
        }

        let dev = mount_entry.device.clone();
        let unmount_out = Command::new("udisksctl")
            .args(["unmount", "-b", &dev])
            .output()
            .map_err(|e| {
                CoreError::Other(format!(
                    "Failed to invoke udisksctl (is udisks2 installed?): {e}"
                ))
            })?;

        if !unmount_out.status.success() {
            let stderr = String::from_utf8_lossy(&unmount_out.stderr).trim().to_string();
            return Err(CoreError::Other(format!(
                "Failed to unmount '{dev}': {stderr}"
            )));
        }

        // Check if any other partitions on the same physical disk remain mounted before powering off
        let mut powered_off = false;
        let canonical_dev = fs::canonicalize(&dev)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| dev.clone());
        if let Some(base_dev) = base_block_device(&canonical_dev) {
            let base_prefix = format!("/dev/{base_dev}");
            let remaining_mounts = read_system_mounts()
                .into_iter()
                .any(|m| {
                    let c = fs::canonicalize(&m.device)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or(m.device);
                    c.starts_with(&base_prefix)
                });
            if !remaining_mounts {
                if let Ok(po) = Command::new("udisksctl")
                    .args(["power-off", "-b", &base_prefix])
                    .output()
                {
                    powered_off = po.status.success();
                }
            }
        }

        let message = if powered_off {
            "Drive safely unmounted and powered off — safe to unplug".to_string()
        } else {
            "Partition safely unmounted — safe to disconnect".to_string()
        };
        Ok(EjectResult {
            unmounted: true,
            powered_off,
            message,
        })
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("diskutil")
            .args(["eject", &mp_str])
            .output()
            .map_err(|e| CoreError::Other(format!("Failed to invoke diskutil: {e}")))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::Other(format!("diskutil eject failed: {stderr}")));
        }
        Ok(EjectResult {
            unmounted: true,
            powered_off: true,
            message: "Drive safely ejected — safe to unplug".to_string(),
        })
    }

    #[cfg(target_os = "windows")]
    {
        let drive_letter = mp_str.trim_end_matches('\\').to_string();
        let ps_cmd = format!(
            "$shell = New-Object -ComObject Shell.Application; $item = $shell.NameSpace(17).ParseName('{drive_letter}'); if ($item) {{ $item.InvokeVerb('Eject') }} else {{ exit 1 }}"
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .output()
            .map_err(|e| CoreError::Other(format!("Failed to invoke eject: {e}")))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::Other(format!("Drive eject failed: {stderr}")));
        }
        Ok(EjectResult {
            unmounted: true,
            powered_off: true,
            message: "Drive safely ejected — safe to unplug".to_string(),
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Err(CoreError::Other(
            "Safe eject is not supported on this platform".to_string(),
        ))
    }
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
