use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("I/O error: {0}")]
    Io(String),
    #[error("state error: {0}")]
    State(String),
    #[error("settings error: {0}")]
    Settings(String),
    #[error("adapter error: {0}")]
    Adapter(String),
    #[error("transaction error: {0}")]
    Transaction(String),
    #[error("another Environ transaction is already running")]
    AlreadyRunning,
}

impl From<std::io::Error> for ServiceError {
    fn from(value: std::io::Error) -> Self {
        ServiceError::Io(value.to_string())
    }
}

#[derive(Debug, Error)]
pub enum ApplyError {
    #[error("{} file(s) changed on disk since the preview was built", .files.len())]
    Conflict { files: Vec<PathBuf> },
    #[error("the plan cannot be applied: {0}")]
    InvalidPlan(String),
    #[error("another Environ transaction is already running")]
    AlreadyRunning,
    #[error("write failed: {message}")]
    WriteFailed {
        message: String,
        rolled_back: bool,
        backup_dir: PathBuf,
    },
    #[error("write failed and rollback was incomplete: {message} (backups: {})", backup_dir.display())]
    RollbackFailed {
        message: String,
        backup_dir: PathBuf,
    },
    #[error("{0}")]
    Service(String),
}

impl ApplyError {
    pub fn conflict_files(&self) -> &[PathBuf] {
        match self {
            ApplyError::Conflict { files } => files,
            _ => &[],
        }
    }
}

impl From<ServiceError> for ApplyError {
    fn from(value: ServiceError) -> Self {
        ApplyError::Service(value.to_string())
    }
}

impl From<std::io::Error> for ApplyError {
    fn from(value: std::io::Error) -> Self {
        ApplyError::Service(value.to_string())
    }
}
