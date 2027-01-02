use std::io::Write;
use std::process::{Command, Stdio};

use crate::models::CoreError;

const SERVICE_NAME: &str = "app.brosync.desktop";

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
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

/// Store a profile's vault passphrase in the OS keyring (stdin piped, never passed on argv on Linux).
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

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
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

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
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

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Ok(())
    }
}
