//! Backup manifests, journals and transaction history.

use std::path::{Path, PathBuf};

use environ_core::{PlanSummary, ShellId};
use serde::{Deserialize, Serialize};

use crate::error::ServiceError;
use crate::fsutil;
use crate::paths::AppPaths;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFile {
    pub path: PathBuf,
    pub existed: bool,
    pub mode: Option<u32>,
    /// Relative path under the transaction directory, e.g. `files/0000.bin`.
    pub backup_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub transaction_id: String,
    pub created_at: String,
    pub summary: PlanSummary,
    pub changed_shells: Vec<ShellId>,
    pub files: Vec<BackupFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Journal {
    pub transaction_id: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionSummary {
    pub transaction_id: String,
    pub created_at: String,
    pub summary: PlanSummary,
    pub changed_shells: Vec<ShellId>,
    pub file_count: usize,
    pub dir: PathBuf,
}

pub fn manifest_path(txn_dir: &Path) -> PathBuf {
    txn_dir.join("manifest.json")
}

pub fn journal_path(txn_dir: &Path) -> PathBuf {
    txn_dir.join("journal.json")
}

pub fn write_manifest(txn_dir: &Path, manifest: &BackupManifest) -> Result<(), ServiceError> {
    let data = serde_json::to_vec_pretty(manifest)
        .map_err(|e| ServiceError::Transaction(format!("could not serialize manifest: {e}")))?;
    fsutil::atomic_write_bytes(&manifest_path(txn_dir), &data, 0o600)?;
    Ok(())
}

pub fn read_manifest(txn_dir: &Path) -> Result<BackupManifest, ServiceError> {
    let data = std::fs::read(manifest_path(txn_dir))?;
    serde_json::from_slice(&data)
        .map_err(|e| ServiceError::Transaction(format!("could not parse manifest: {e}")))
}

pub fn write_journal(txn_dir: &Path, journal: &Journal) -> Result<(), ServiceError> {
    let data = serde_json::to_vec_pretty(journal)
        .map_err(|e| ServiceError::Transaction(format!("could not serialize journal: {e}")))?;
    fsutil::atomic_write_bytes(&journal_path(txn_dir), &data, 0o600)?;
    Ok(())
}

pub fn read_journal(txn_dir: &Path) -> Option<Journal> {
    let data = std::fs::read(journal_path(txn_dir)).ok()?;
    serde_json::from_slice(&data).ok()
}

/// All complete or rolled-back transactions with a manifest, newest first.
pub fn list_transactions(paths: &AppPaths) -> Result<Vec<TransactionSummary>, ServiceError> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(&paths.backups_dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(manifest) = read_manifest(&dir) else {
            continue;
        };
        if let Some(journal) = read_journal(&dir)
            && journal.status != "complete"
        {
            continue;
        }
        out.push(TransactionSummary {
            transaction_id: manifest.transaction_id,
            created_at: manifest.created_at,
            summary: manifest.summary,
            changed_shells: manifest.changed_shells,
            file_count: manifest.files.len(),
            dir,
        });
    }
    out.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.transaction_id.cmp(&a.transaction_id))
    });
    Ok(out)
}

/// Transaction directories whose journal says a write was in progress (crash recovery).
pub fn find_interrupted(paths: &AppPaths) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&paths.backups_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if dir.is_dir()
            && let Some(j) = read_journal(&dir)
            && j.status == "in_progress"
        {
            out.push(dir);
        }
    }
    out.sort();
    out
}

/// Restores every file recorded in a transaction's manifest to its before-state and
/// marks the journal rolled back. Used for both rollback and crash recovery.
pub fn restore_manifest_files(txn_dir: &Path, manifest: &BackupManifest) -> Result<(), String> {
    let mut errors = Vec::new();
    for file in manifest.files.iter().rev() {
        if file.existed {
            let Some(name) = &file.backup_name else {
                errors.push(format!("missing backup entry for {}", file.path.display()));
                continue;
            };
            let data = match std::fs::read(txn_dir.join(name)) {
                Ok(d) => d,
                Err(e) => {
                    errors.push(format!(
                        "could not read backup for {}: {e}",
                        file.path.display()
                    ));
                    continue;
                }
            };
            // If the file was never changed (or was already restored), do not rewrite it.
            // This also lets rollback succeed when the original was never modifiable.
            if fsutil::read_optional(&file.path).ok().flatten().as_deref() == Some(data.as_slice())
            {
                continue;
            }
            if let Err(e) =
                fsutil::atomic_write_bytes(&file.path, &data, file.mode.unwrap_or(0o600))
            {
                errors.push(format!("could not restore {}: {e}", file.path.display()));
                continue;
            }
            if let Some(mode) = file.mode
                && let Ok(target) = fsutil::resolve_write_target(&file.path)
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode));
            }
        } else if let Err(e) = fsutil::remove_file_if_exists(&file.path) {
            errors.push(format!("could not remove {}: {e}", file.path.display()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Rolls back any transaction whose journal was left `in_progress` by a crash.
/// Returns the recovered transaction IDs.
pub fn recover_interrupted(paths: &AppPaths) -> Vec<String> {
    let mut recovered = Vec::new();
    for dir in find_interrupted(paths) {
        let Some(journal) = read_journal(&dir) else {
            continue;
        };
        let Ok(manifest) = read_manifest(&dir) else {
            continue;
        };
        if restore_manifest_files(&dir, &manifest).is_ok() {
            let _ = write_journal(
                &dir,
                &Journal {
                    transaction_id: journal.transaction_id.clone(),
                    status: "rolled_back".to_string(),
                },
            );
            recovered.push(journal.transaction_id);
        }
    }
    recovered
}

/// Removes the oldest complete backup directories beyond `retention`.
pub fn prune_backups(paths: &AppPaths, retention: usize, keep_dir: &Path) {
    let keep = retention.max(1);
    let Ok(list) = list_transactions(paths) else {
        return;
    };
    let mut kept = 0usize;
    for txn in list {
        if txn.dir == keep_dir {
            kept += 1;
            continue;
        }
        if kept < keep {
            kept += 1;
            continue;
        }
        // Do not delete interrupted transactions; recovery needs them.
        if let Some(j) = read_journal(&txn.dir)
            && j.status == "in_progress"
        {
            continue;
        }
        let _ = std::fs::remove_dir_all(&txn.dir);
    }
}
