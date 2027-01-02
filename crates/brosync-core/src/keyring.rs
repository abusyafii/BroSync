#[cfg(target_os = "linux")]
use std::io::Write;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::{Command, Stdio};

use crate::models::CoreError;

const SERVICE_NAME: &str = "app.brosync.desktop";

#[cfg(target_os = "windows")]
mod win_cred {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use crate::models::CoreError;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written_low: u32,
        last_written_high: u32,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut core::ffi::c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut core::ffi::c_void);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn target_key(service: &str, profile_id: &str) -> Vec<u16> {
        to_wide(&format!("{service}:{profile_id}"))
    }

    pub fn store(service: &str, profile_id: &str, passphrase: &str) -> Result<(), CoreError> {
        let mut target = target_key(service, profile_id);
        let mut user = to_wide(profile_id);
        let mut secret = passphrase.as_bytes().to_vec();

        let cred = CredentialW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written_low: 0,
            last_written_high: 0,
            credential_blob_size: secret.len() as u32,
            credential_blob: secret.as_mut_ptr(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };

        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            return Err(CoreError::Other(
                "Failed to store passphrase in Windows Credential Manager".to_string(),
            ));
        }
        Ok(())
    }

    pub fn get(service: &str, profile_id: &str) -> Result<Option<String>, CoreError> {
        let target = target_key(service, profile_id);
        let mut cred_ptr: *mut CredentialW = std::ptr::null_mut();
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
        if ok == 0 || cred_ptr.is_null() {
            return Ok(None);
        }
        let result = unsafe {
            let cred = &*cred_ptr;
            if cred.credential_blob.is_null() || cred.credential_blob_size == 0 {
                None
            } else {
                let slice = std::slice::from_raw_parts(
                    cred.credential_blob,
                    cred.credential_blob_size as usize,
                );
                let s = String::from_utf8_lossy(slice).into_owned();
                if s.is_empty() { None } else { Some(s) }
            }
        };
        unsafe {
            CredFree(cred_ptr.cast());
        }
        Ok(result)
    }

    pub fn delete(service: &str, profile_id: &str) -> Result<(), CoreError> {
        let target = target_key(service, profile_id);
        unsafe {
            let _ = CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0);
        }
        Ok(())
    }
}

/// Check if an OS keyring helper is available on this machine.
pub fn is_keyring_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        Command::new("secret-tool")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("security")
            .arg("-h")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Store a profile's vault passphrase in the OS keyring.
pub fn store_profile_passphrase(profile_id: &str, passphrase: &str) -> Result<(), CoreError> {
    if profile_id.trim().is_empty() || passphrase.is_empty() {
        return Err(CoreError::Other(
            "Profile ID and passphrase must not be empty".to_string(),
        ));
    }

    #[cfg(target_os = "linux")]
    {
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label",
                &format!("BroSync Vault ({profile_id})"),
                "service",
                SERVICE_NAME,
                "profile_id",
                profile_id,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                CoreError::Other(format!(
                    "OS keyring unavailable (install `libsecret-tools` for `secret-tool`): {e}"
                ))
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(passphrase.as_bytes())?;
        }
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::Other(format!(
                "Failed to store passphrase in keyring: {err}"
            )));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                SERVICE_NAME,
                "-a",
                profile_id,
                "-w",
                passphrase,
            ])
            .output()?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(CoreError::Other(format!(
                "Failed to store passphrase in macOS Keychain: {err}"
            )));
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        win_cred::store(SERVICE_NAME, profile_id, passphrase)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Err(CoreError::Other(
            "OS keyring integration is not supported on this platform yet".to_string(),
        ))
    }
}

/// Retrieve a profile's stored vault passphrase from the OS keyring (returns `Ok(None)` if not saved).
pub fn get_profile_passphrase(profile_id: &str) -> Result<Option<String>, CoreError> {
    if profile_id.trim().is_empty() {
        return Ok(None);
    }

    #[cfg(target_os = "linux")]
    {
        let out = Command::new("secret-tool")
            .args(["lookup", "service", SERVICE_NAME, "profile_id", profile_id])
            .output();
        match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout)
                    .trim_end_matches(&['\r', '\n'][..])
                    .to_string();
                if s.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(s))
                }
            }
            _ => Ok(None),
        }
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("security")
            .args(["find-generic-password", "-w", "-s", SERVICE_NAME, "-a", profile_id])
            .output();
        match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout)
                    .trim_end_matches(&['\r', '\n'][..])
                    .to_string();
                if s.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(s))
                }
            }
            _ => Ok(None),
        }
    }

    #[cfg(target_os = "windows")]
    {
        win_cred::get(SERVICE_NAME, profile_id)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Ok(None)
    }
}

/// Delete a profile's stored vault passphrase from the OS keyring.
pub fn delete_profile_passphrase(profile_id: &str) -> Result<(), CoreError> {
    if profile_id.trim().is_empty() {
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("secret-tool")
            .args(["clear", "service", SERVICE_NAME, "profile_id", profile_id])
            .output();
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("security")
            .args(["delete-generic-password", "-s", SERVICE_NAME, "-a", profile_id])
            .output();
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        win_cred::delete(SERVICE_NAME, profile_id)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        Ok(())
    }
}
