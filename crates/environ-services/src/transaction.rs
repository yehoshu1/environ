//! Transactional apply: verify fingerprints, back up, write atomically, commit state last,
//! and roll back on any error.

use std::fs::OpenOptions;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use environ_core::{AppSettings, ApplyPlan, ApplyReceipt, new_id, now_rfc3339};

use crate::backup::{
    BackupFile, BackupManifest, Journal, prune_backups, restore_manifest_files, write_journal,
    write_manifest,
};
use crate::error::{ApplyError, ServiceError};
use crate::fsutil::{self, create_dir_all_private};
use crate::paths::AppPaths;
use crate::state_store::{fingerprint_file, parse_state};

struct AppLock {
    file: std::fs::File,
}

impl AppLock {
    fn acquire(path: &Path) -> Result<Self, ApplyError> {
        if let Some(parent) = path.parent() {
            create_dir_all_private(parent).map_err(|e| ApplyError::WriteFailed {
                message: format!("could not create lock directory: {e}"),
                rolled_back: true,
                backup_dir: parent.to_path_buf(),
            })?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)
            .map_err(|e| ApplyError::WriteFailed {
                message: format!("could not open lock file: {e}"),
                rolled_back: true,
                backup_dir: path.to_path_buf(),
            })?;
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => Ok(Self { file }),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Err(ApplyError::AlreadyRunning),
            Err(e) if e.raw_os_error() == Some(11) => Err(ApplyError::AlreadyRunning),
            Err(e) => Err(ApplyError::WriteFailed {
                message: format!("could not lock {}: {e}", path.display()),
                rolled_back: true,
                backup_dir: path.to_path_buf(),
            }),
        }
    }
}

impl Drop for AppLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

fn file_mode(path: &Path) -> Option<u32> {
    std::fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o777)
}

/// Applies `plan` transactionally. The caller must pass the same working copy that produced
/// the plan; state.toml content is already part of the plan.
pub fn apply_plan(
    paths: &AppPaths,
    plan: &ApplyPlan,
    settings: &AppSettings,
) -> Result<ApplyReceipt, ApplyError> {
    if plan.has_errors() {
        let msg = plan
            .errors()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ApplyError::InvalidPlan(msg));
    }
    if !plan.can_apply() {
        return Err(ApplyError::InvalidPlan(
            "there are no changes to apply".into(),
        ));
    }

    paths.ensure_dirs().map_err(|e| ApplyError::WriteFailed {
        message: format!("could not create Environ directories: {e}"),
        rolled_back: true,
        backup_dir: paths.state_dir.clone(),
    })?;

    let _lock = AppLock::acquire(&paths.state_dir.join("app.lock"))?;

    // 1. Re-verify every fingerprint under lock before touching anything.
    let mut conflicts: Vec<PathBuf> = Vec::new();
    let state_fp = fingerprint_file(&paths.state_file)?;
    if state_fp != plan.state_fingerprint {
        conflicts.push(paths.state_file.clone());
    }
    for fp in &plan.fingerprints {
        match fingerprint_file(&fp.path) {
            Ok(current) if current == *fp => {}
            _ => conflicts.push(fp.path.clone()),
        }
    }
    conflicts.sort();
    conflicts.dedup();
    if !conflicts.is_empty() {
        return Err(ApplyError::Conflict { files: conflicts });
    }

    // 2. Back up state.toml and every planned file before the first write.
    let txn_dir = paths.backups_dir.join(&plan.id);
    let files_dir = txn_dir.join("files");
    create_dir_all_private(&files_dir)?;
    let mut backup_files: Vec<BackupFile> = Vec::new();
    let mut targets: Vec<PathBuf> = Vec::new();
    targets.push(paths.state_file.clone());
    for file in &plan.files {
        if !targets.contains(&file.path) {
            targets.push(file.path.clone());
        }
    }
    for (idx, path) in targets.iter().enumerate() {
        match fsutil::read_optional(path) {
            Ok(Some(bytes)) => {
                let name = format!("files/{idx:04}.bin");
                fsutil::atomic_write_bytes(&txn_dir.join(&name), &bytes, 0o600)?;
                backup_files.push(BackupFile {
                    path: path.clone(),
                    existed: true,
                    mode: file_mode(path),
                    backup_name: Some(name),
                });
            }
            Ok(None) => backup_files.push(BackupFile {
                path: path.clone(),
                existed: false,
                mode: None,
                backup_name: None,
            }),
            Err(e) => {
                return Err(ApplyError::WriteFailed {
                    message: format!("could not read {} for backup: {e}", path.display()),
                    rolled_back: true,
                    backup_dir: txn_dir,
                });
            }
        }
    }
    let manifest = BackupManifest {
        transaction_id: plan.id.clone(),
        created_at: now_rfc3339(),
        summary: plan.summary.clone(),
        changed_shells: plan.changed_shells.clone(),
        files: backup_files,
    };
    write_manifest(&txn_dir, &manifest)?;
    write_journal(
        &txn_dir,
        &Journal {
            transaction_id: plan.id.clone(),
            status: "in_progress".to_string(),
        },
    )?;

    // 3. Write planned files, then state.toml last (the commit point).
    let mut write_error: Option<String> = None;
    for file in &plan.files {
        let result = match &file.after {
            Some(after) => {
                fsutil::atomic_write_bytes(&file.path, after.as_bytes(), 0o600).map(|_| ())
            }
            None => fsutil::remove_file_if_exists(&file.path).map(|_| ()),
        };
        if let Err(e) = result {
            write_error = Some(format!("could not write {}: {e}", file.path.display()));
            break;
        }
    }
    if write_error.is_none()
        && let Err(e) =
            fsutil::atomic_write_bytes(&paths.state_file, plan.new_state_toml.as_bytes(), 0o600)
    {
        write_error = Some(format!(
            "could not write {}: {e}",
            paths.state_file.display()
        ));
    }

    if let Some(message) = write_error {
        return Err(rollback(txn_dir, &manifest, message));
    }

    // 4. Commit: mark the journal complete and prune old backups.
    write_journal(
        &txn_dir,
        &Journal {
            transaction_id: plan.id.clone(),
            status: "complete".to_string(),
        },
    )?;
    prune_backups(paths, settings.backup_retention, &txn_dir);

    // 5. Build the receipt from the state that was just committed.
    let persisted = parse_state(&plan.new_state_toml)?;
    let state = persisted.environment();
    Ok(ApplyReceipt {
        transaction_id: plan.id.clone(),
        state,
        applied: persisted.applied.unwrap_or_default(),
        changed_shells: plan.changed_shells.clone(),
        files_written: plan.files.iter().map(|f| f.path.clone()).collect(),
        backup_dir: Some(txn_dir),
    })
}

fn rollback(txn_dir: PathBuf, manifest: &BackupManifest, message: String) -> ApplyError {
    match restore_manifest_files(&txn_dir, manifest) {
        Ok(()) => {
            let _ = write_journal(
                &txn_dir,
                &Journal {
                    transaction_id: manifest.transaction_id.clone(),
                    status: "rolled_back".to_string(),
                },
            );
            ApplyError::WriteFailed {
                message,
                rolled_back: true,
                backup_dir: txn_dir,
            }
        }
        Err(rollback_error) => ApplyError::RollbackFailed {
            message: format!("{message}; rollback error: {rollback_error}"),
            backup_dir: txn_dir,
        },
    }
}

/// Generates a fresh transaction ID (exposed for tests and callers that need a dry-run ID).
pub fn new_transaction_id() -> String {
    new_id()
}

/// Helper for tests: acquire the apply lock and fail if another transaction is active.
pub fn check_lock_available(paths: &AppPaths) -> Result<(), ServiceError> {
    let _lock = AppLock::acquire(&paths.state_dir.join("app.lock"))
        .map_err(|_| ServiceError::AlreadyRunning)?;
    Ok(())
}
