pub mod catalog;
pub mod crypto;
pub mod differ;
pub mod drives;
pub mod executor;
pub mod history;
pub mod ignore;
pub mod keyring;
pub mod models;
pub mod profiles;
pub mod rename;
pub mod scanner;
pub mod versioning;

pub use catalog::{
    default_catalog_db_path, find_cross_drive_duplicates, index_drive_snapshot,
    list_catalog_drives, remove_catalog_drive, search_catalog, verify_drive_integrity,
};
pub use crypto::{
    decrypt_file, decrypt_path, encrypt_file_atomic, encrypted_dest_path,
    ensure_or_verify_vault_canary, strip_encrypted_ext, verify_encrypted_file_passphrase,
    ENCRYPTED_EXT, VAULT_CANARY_FILENAME,
};
pub use differ::scan_and_diff;
pub use drives::{
    get_disk_space, is_mtp_path, is_network_path, list_mounted_drives, normalize_long_path,
    resolve_mount_for_path, safe_eject_drive, split_path_into_drive_and_relative,
};
pub use executor::{execute_sync, execute_sync_controlled, PauseController};
pub use history::{
    append_history, clear_history, default_data_dir, default_history_path, default_logs_dir,
    export_history_entry_csv, export_history_entry_json, export_history_entry_txt,
    generate_history_id, load_history,
};
pub use ignore::{built_in_ignore_presets, load_ignore_file_patterns, IgnoreMatcher, DEFAULT_IGNORE_PATTERNS};
pub use keyring::{
    delete_profile_passphrase, get_profile_passphrase, is_keyring_available,
    store_profile_passphrase,
};
pub use models::*;
pub use profiles::{
    default_config_dir, default_profiles_path, delete_profile, generate_profile_id, load_profiles,
    mark_profile_synced, resolve_profile, save_profiles, upsert_profile,
};
pub use rename::detect_moves_and_renames;
pub use versioning::{
    archive_existing_file, current_snapshot_id, list_archived_versions, prune_archive,
    restore_archived_version, ARCHIVE_DIR_NAME,
};
