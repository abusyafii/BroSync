use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use filetime::{set_file_mtime, FileTime};
use rand::RngCore;
use walkdir::WalkDir;

use crate::models::CoreError;

pub const ENCRYPTED_EXT: &str = ".brosync.enc";
pub const VAULT_CANARY_FILENAME: &str = ".brosync.vault.check";
const VAULT_CANARY_PAYLOAD: &[u8] = b"BROSYNC_VAULT_OK_V1";
const MAGIC: &[u8; 8] = b"BSENC1\0\0";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const CHUNK_SIZE: usize = 64 * 1024; // 64 KiB streaming chunks
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 8 + SALT_LEN + NONCE_LEN + 4 + 8 + 8; // 56 bytes

#[derive(Debug, Clone)]
pub struct VaultHeader {
    pub salt: [u8; SALT_LEN],
    pub base_nonce: [u8; NONCE_LEN],
    pub chunk_size: u32,
    pub orig_size: u64,
    pub orig_mtime: i64,
}

fn derive_key(passphrase: &str, salt: &[u8; SALT_LEN]) -> Result<[u8; 32], CoreError> {
    // Argon2id (19 MiB, 2 iterations, 1 lane — OWASP interactive/file-vault baseline, fast & strong)
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|e| CoreError::Other(format!("Argon2 params error: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; 32];
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| CoreError::Other(format!("Argon2id key derivation failed: {e}")))?;
    Ok(key)
}

fn chunk_nonce(base_nonce: &[u8; NONCE_LEN], chunk_index: u64) -> [u8; NONCE_LEN] {
    let mut nonce = *base_nonce;
    let idx_bytes = chunk_index.to_le_bytes();
    for i in 0..8 {
        nonce[4 + i] ^= idx_bytes[i];
    }
    nonce
}

fn chunk_aad(chunk_index: u64, is_final: bool) -> [u8; 9] {
    let mut aad = [0u8; 9];
    aad[..8].copy_from_slice(&chunk_index.to_le_bytes());
    aad[8] = u8::from(is_final);
    aad
}

fn encode_header(h: &VaultHeader) -> [u8; HEADER_LEN] {
    let mut out = [0u8; HEADER_LEN];
    out[0..8].copy_from_slice(MAGIC);
    out[8..24].copy_from_slice(&h.salt);
    out[24..36].copy_from_slice(&h.base_nonce);
    out[36..40].copy_from_slice(&h.chunk_size.to_le_bytes());
    out[40..48].copy_from_slice(&h.orig_size.to_le_bytes());
    out[48..56].copy_from_slice(&h.orig_mtime.to_le_bytes());
    out
}

pub fn decode_header(buf: &[u8; HEADER_LEN]) -> Result<VaultHeader, CoreError> {
    if &buf[0..8] != MAGIC {
        return Err(CoreError::Other(
            "Invalid BroSync encrypted file header (not BSENC1)".to_string(),
        ));
    }
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&buf[8..24]);
    let mut base_nonce = [0u8; NONCE_LEN];
    base_nonce.copy_from_slice(&buf[24..36]);
    let chunk_size = u32::from_le_bytes(buf[36..40].try_into().unwrap());
    let orig_size = u64::from_le_bytes(buf[40..48].try_into().unwrap());
    let orig_mtime = i64::from_le_bytes(buf[48..56].try_into().unwrap());
    if chunk_size == 0 || chunk_size > 16 * 1024 * 1024 {
        return Err(CoreError::Other("Invalid encrypted chunk size".to_string()));
    }
    Ok(VaultHeader {
        salt,
        base_nonce,
        chunk_size,
        orig_size,
        orig_mtime,
    })
}

pub fn encrypted_dest_path(plain_dest: &Path) -> PathBuf {
    let mut os = plain_dest.as_os_str().to_os_string();
    os.push(ENCRYPTED_EXT);
    PathBuf::from(os)
}

pub fn strip_encrypted_ext(path: &str) -> Option<&str> {
    path.strip_suffix(ENCRYPTED_EXT)
}

/// Read only the 56-byte authenticated metadata header (`orig_size`, `orig_mtime`) from a `.brosync.enc` file
/// without deriving keys or decrypting payload bytes (used for fast incremental diffing).
pub fn read_vault_header(path: &Path) -> Result<VaultHeader, CoreError> {
    let mut reader = File::open(path)?;
    let mut hdr_buf = [0u8; HEADER_LEN];
    reader.read_exact(&mut hdr_buf)?;
    decode_header(&hdr_buf)
}

/// Stream-encrypt `src_path` into `dst_enc_path` using atomic `.tmp` + ChaCha20-Poly1305 + Argon2id.
pub fn encrypt_file_atomic<F>(
    src_path: &Path,
    dst_enc_path: &Path,
    passphrase: &str,
    cancel_flag: &AtomicBool,
    on_chunk: &mut F,
) -> Result<u64, CoreError>
where
    F: FnMut(u64),
{
    if passphrase.is_empty() {
        return Err(CoreError::Other(
            "Encryption passphrase cannot be empty".to_string(),
        ));
    }
    if let Some(parent) = dst_enc_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let src_meta = fs::metadata(src_path)?;
    let orig_size = src_meta.len();
    let orig_mtime = src_meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut salt = [0u8; SALT_LEN];
    let mut base_nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut base_nonce);

    let key_bytes = derive_key(passphrase, &salt)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

    let header = VaultHeader {
        salt,
        base_nonce,
        chunk_size: CHUNK_SIZE as u32,
        orig_size,
        orig_mtime,
    };

    let tmp_name = format!(
        ".brosync.{}.tmp",
        dst_enc_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "vault".to_string())
    );
    let tmp_path = dst_enc_path.with_file_name(tmp_name);

    let res: Result<u64, CoreError> = (|| {
        let mut reader = File::open(src_path)?;
        let mut writer = File::create(&tmp_path)?;
        writer.write_all(&encode_header(&header))?;

        let mut buf = vec![0u8; CHUNK_SIZE];
        let mut chunk_index: u64 = 0;
        let mut bytes_read_total: u64 = 0;

        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                return Err(CoreError::Cancelled);
            }

            let mut filled = 0usize;
            while filled < buf.len() {
                let n = reader.read(&mut buf[filled..])?;
                if n == 0 {
                    break;
                }
                filled += n;
            }

            if filled == 0 && chunk_index > 0 {
                break;
            }

            bytes_read_total = bytes_read_total.saturating_add(filled as u64);
            let is_final = bytes_read_total >= orig_size || filled < buf.len();

            let nonce_bytes = chunk_nonce(&base_nonce, chunk_index);
            let aad = chunk_aad(chunk_index, is_final);
            let ciphertext = cipher
                .encrypt(
                    Nonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: &buf[..filled],
                        aad: &aad,
                    },
                )
                .map_err(|e| CoreError::Other(format!("Encryption error: {e}")))?;

            let ct_len = ciphertext.len() as u32;
            writer.write_all(&ct_len.to_le_bytes())?;
            writer.write_all(&ciphertext)?;

            on_chunk(filled as u64);
            chunk_index += 1;

            if is_final {
                break;
            }
        }

        let _ = writer.sync_data();
        drop(writer);

        if let Ok(st) = src_meta.modified() {
            let _ = set_file_mtime(&tmp_path, FileTime::from_system_time(st));
        }

        fs::rename(&tmp_path, dst_enc_path)?;
        Ok(bytes_read_total)
    })();

    if res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    res
}

/// Decrypt a single `.brosync.enc` vault file back to `dst_plain_path`.
pub fn decrypt_file(
    src_enc_path: &Path,
    dst_plain_path: &Path,
    passphrase: &str,
) -> Result<u64, CoreError> {
    let mut reader = File::open(src_enc_path)?;
    let mut hdr_buf = [0u8; HEADER_LEN];
    reader.read_exact(&mut hdr_buf)?;
    let header = decode_header(&hdr_buf)?;

    let key_bytes = derive_key(passphrase, &header.salt)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

    if let Some(parent) = dst_plain_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_name = format!(
        ".brosync.{}.tmp",
        dst_plain_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "decrypted".to_string())
    );
    let tmp_path = dst_plain_path.with_file_name(tmp_name);

    let res: Result<u64, CoreError> = (|| {
        let mut writer = File::create(&tmp_path)?;
        let mut chunk_index: u64 = 0;
        let mut written_total: u64 = 0;

        loop {
            let mut len_buf = [0u8; 4];
            match reader.read_exact(&mut len_buf) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Err(CoreError::Other(
                        "Encrypted file is truncated (missing final authenticated chunk)"
                            .to_string(),
                    ));
                }
                Err(e) => return Err(CoreError::Io(e)),
            }

            let ct_len = u32::from_le_bytes(len_buf) as usize;
            if ct_len < TAG_LEN || ct_len > (header.chunk_size as usize) + TAG_LEN {
                return Err(CoreError::Other("Corrupted ciphertext chunk length".to_string()));
            }

            let mut ct_buf = vec![0u8; ct_len];
            reader.read_exact(&mut ct_buf)?;

            let expected_plain = ct_len - TAG_LEN;
            let is_final = written_total.saturating_add(expected_plain as u64) >= header.orig_size
                && (header.orig_size > 0 || chunk_index == 0);

            let nonce_bytes = chunk_nonce(&header.base_nonce, chunk_index);
            let aad = chunk_aad(chunk_index, is_final);

            let plaintext = cipher
                .decrypt(
                    Nonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: &ct_buf,
                        aad: &aad,
                    },
                )
                .map_err(|_| {
                    CoreError::Other(
                        "Decryption failed: wrong passphrase or tampered vault file".to_string(),
                    )
                })?;

            writer.write_all(&plaintext)?;
            written_total = written_total.saturating_add(plaintext.len() as u64);
            chunk_index += 1;

            if is_final {
                break;
            }
        }

        if written_total != header.orig_size {
            return Err(CoreError::Other(
                "Decrypted byte length does not match header".to_string(),
            ));
        }

        let _ = writer.sync_data();
        drop(writer);

        if header.orig_mtime > 0 {
            let _ = set_file_mtime(&tmp_path, FileTime::from_unix_time(header.orig_mtime, 0));
        }

        fs::rename(&tmp_path, dst_plain_path)?;
        Ok(written_total)
    })();

    if res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    res
}

/// Decrypt either a single `.brosync.enc` file OR an entire directory tree of encrypted vault files into `output_dir`.
pub fn decrypt_path(
    input_path: &Path,
    output_dir: &Path,
    passphrase: &str,
) -> Result<usize, CoreError> {
    if !input_path.exists() {
        return Err(CoreError::PathNotFound(input_path.display().to_string()));
    }
    fs::create_dir_all(output_dir)?;

    if input_path.is_file() {
        let file_name = input_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "decrypted.bin".to_string());
        let plain_name = strip_encrypted_ext(&file_name).unwrap_or(&file_name);
        decrypt_file(input_path, &output_dir.join(plain_name), passphrase)?;
        return Ok(1);
    }

    let mut count = 0usize;
    for entry in WalkDir::new(input_path)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(input_path) else {
            continue;
        };
        let rel_str = rel.to_string_lossy();
        let Some(plain_rel) = strip_encrypted_ext(&rel_str) else {
            continue;
        };
        decrypt_file(entry.path(), &output_dir.join(plain_rel), passphrase)?;
        count += 1;
    }

    Ok(count)
}

/// Verify an existing vault's passphrase using `.brosync.vault.check` (or an existing `.brosync.enc` file),
/// or create `.brosync.vault.check` if this is a brand-new encrypted vault.
/// Prevents accidentally mixing two different passphrases in the same destination vault.
pub fn ensure_or_verify_vault_canary(vault_root: &Path, passphrase: &str) -> Result<bool, CoreError> {
    if passphrase.is_empty() {
        return Err(CoreError::Other("Vault passphrase cannot be empty".to_string()));
    }
    let canary_path = vault_root.join(VAULT_CANARY_FILENAME);

    if canary_path.is_file() {
        let verified = verify_encrypted_file_passphrase(&canary_path, passphrase)?;
        if !verified {
            return Err(CoreError::Other(
                "Vault passphrase mismatch: destination vault was encrypted with a different passphrase"
                    .to_string(),
            ));
        }
        return Ok(true);
    }

    // No canary yet: check if there is already an existing `.brosync.enc` file in the vault
    for entry in WalkDir::new(vault_root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.ends_with(ENCRYPTED_EXT) {
            if !verify_encrypted_file_passphrase(entry.path(), passphrase)? {
                return Err(CoreError::Other(
                    "Vault passphrase mismatch: existing encrypted files in destination use a different passphrase"
                        .to_string(),
                ));
            }
            break;
        }
    }

    // Write canary atomically
    let tmp_plain = vault_root.join(".brosync.canary.plain.tmp");
    let cancel = AtomicBool::new(false);
    let res = (|| -> Result<(), CoreError> {
        fs::write(&tmp_plain, VAULT_CANARY_PAYLOAD)?;
        encrypt_file_atomic(&tmp_plain, &canary_path, passphrase, &cancel, &mut |_| {})?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp_plain);
    res?;
    Ok(true)
}

/// Verify that `passphrase` can decrypt at least the first authenticated chunk of `enc_path`.
pub fn verify_encrypted_file_passphrase(enc_path: &Path, passphrase: &str) -> Result<bool, CoreError> {
    let mut reader = File::open(enc_path)?;
    let mut hdr_buf = [0u8; HEADER_LEN];
    if reader.read_exact(&mut hdr_buf).is_err() {
        return Ok(false);
    }
    let Ok(header) = decode_header(&hdr_buf) else {
        return Ok(false);
    };
    let key_bytes = derive_key(passphrase, &header.salt)?;
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));

    let mut len_buf = [0u8; 4];
    if reader.read_exact(&mut len_buf).is_err() {
        return Ok(false);
    }
    let raw_len = u32::from_le_bytes(len_buf);
    let is_final = (raw_len & 0x8000_0000) != 0;
    let ct_len = (raw_len & 0x7FFF_FFFF) as usize;
    if ct_len < TAG_LEN || ct_len > (header.chunk_size as usize) + TAG_LEN + 64 {
        return Ok(false);
    }
    let mut ciphertext = vec![0u8; ct_len];
    if reader.read_exact(&mut ciphertext).is_err() {
        return Ok(false);
    }
    let nonce_bytes = chunk_nonce(&header.base_nonce, 0);
    let aad = chunk_aad(0, is_final);
    Ok(cipher
        .decrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn encrypts_and_decrypts_multi_chunk_file_and_rejects_wrong_passphrase() {
        let dir = tempdir().unwrap();
        let plain_src = dir.path().join("taxes_2026.pdf");
        let enc_file = encrypted_dest_path(&dir.path().join("vault/taxes_2026.pdf"));
        let out_dir = dir.path().join("restored");

        // 150 KB (> 2 encrypted 64 KB chunks)
        let payload: Vec<u8> = (0..(150 * 1024)).map(|i| ((i * 31) % 256) as u8).collect();
        fs::write(&plain_src, &payload).unwrap();

        let cancel = AtomicBool::new(false);
        let written =
            encrypt_file_atomic(&plain_src, &enc_file, "super-secret-pass", &cancel, &mut |_| {})
                .unwrap();
        assert_eq!(written, payload.len() as u64);
        assert!(enc_file.exists());

        // Wrong passphrase must fail cleanly
        let bad = decrypt_path(&enc_file, &out_dir, "wrong-pass");
        assert!(bad.is_err());

        // Correct passphrase restores exact bytes
        let count = decrypt_path(&enc_file, &out_dir, "super-secret-pass").unwrap();
        assert_eq!(count, 1);
        assert_eq!(fs::read(out_dir.join("taxes_2026.pdf")).unwrap(), payload);
    }

    #[test]
    fn encrypts_and_decrypts_empty_file() {
        let dir = tempdir().unwrap();
        let empty = dir.path().join("empty.txt");
        let enc = encrypted_dest_path(&dir.path().join("empty.txt"));
        let out = dir.path().join("plain.txt");
        fs::write(&empty, b"").unwrap();

        let cancel = AtomicBool::new(false);
        encrypt_file_atomic(&empty, &enc, "pw", &cancel, &mut |_| {}).unwrap();
        let n = decrypt_file(&enc, &out, "pw").unwrap();
        assert_eq!(n, 0);
        assert_eq!(fs::read(&out).unwrap(), b"");
    }
}
