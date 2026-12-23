//! Environ services: XDG paths, state, planning, transactions, backups and restart.

pub mod backup;
pub mod error;
pub mod fsutil;
pub mod paths;
pub mod planner;
pub mod restart;
pub mod state_store;
pub mod transaction;
pub mod workspace_service;

pub use backup::{BackupManifest, Journal, TransactionSummary};
pub use error::{ApplyError, ServiceError};
pub use paths::AppPaths;
pub use planner::{MAX_DOTFILE_BYTES, build_plan, make_diff};
pub use restart::{PendingRestartStore, SystemShellRestarter};
pub use workspace_service::{
    Bootstrap, ImportEntry, ImportReport, ShellDetection, VerifyReport, WorkspaceService,
};
