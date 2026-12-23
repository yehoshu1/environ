//! Loading and saving state.toml, settings.toml and file fingerprints.

use std::path::Path;

use environ_core::{
    AppSettings, CURRENT_SCHEMA_VERSION, FileFingerprint, PersistedState, sha256_hex,
};

use crate::error::ServiceError;
use crate::fsutil;
use crate::paths::AppPaths;

#[derive(Debug, Clone)]
pub struct LoadedState {
    pub persisted: PersistedState,
    pub raw: Option<String>,
    pub fingerprint: FileFingerprint,
}

pub fn fingerprint_bytes(path: &Path, bytes: Option<&[u8]>) -> FileFingerprint {
    match bytes {
        Some(bytes) => FileFingerprint {
            path: path.to_path_buf(),
            existed: true,
            sha256: sha256_hex(bytes),
        },
        None => FileFingerprint::absent(path),
    }
}

pub fn fingerprint_file(path: &Path) -> Result<FileFingerprint, ServiceError> {
    match fsutil::read_optional(path)? {
        Some(bytes) => Ok(fingerprint_bytes(path, Some(&bytes))),
        None => Ok(FileFingerprint::absent(path)),
    }
}

pub fn parse_state(content: &str) -> Result<PersistedState, ServiceError> {
    let state: PersistedState = toml::from_str(content)
        .map_err(|e| ServiceError::State(format!("could not parse state.toml: {e}")))?;
    if state.schema_version != CURRENT_SCHEMA_VERSION {
        return Err(ServiceError::State(format!(
            "state.toml uses schema_version {} but this version of Environ supports {}",
            state.schema_version, CURRENT_SCHEMA_VERSION
        )));
    }
    Ok(state)
}

pub fn load_state(paths: &AppPaths) -> Result<LoadedState, ServiceError> {
    match fsutil::read_optional(&paths.state_file)? {
        None => Ok(LoadedState {
            persisted: PersistedState::default(),
            raw: None,
            fingerprint: FileFingerprint::absent(&paths.state_file),
        }),
        Some(bytes) => {
            let raw = String::from_utf8(bytes.clone()).map_err(|_| {
                ServiceError::State(format!("{} is not valid UTF-8", paths.state_file.display()))
            })?;
            let persisted = parse_state(&raw)?;
            Ok(LoadedState {
                fingerprint: fingerprint_bytes(&paths.state_file, Some(&bytes)),
                persisted,
                raw: Some(raw),
            })
        }
    }
}

pub fn serialize_state(state: &PersistedState) -> Result<String, ServiceError> {
    toml::to_string_pretty(state)
        .map_err(|e| ServiceError::State(format!("could not serialize state: {e}")))
}

pub fn load_settings(paths: &AppPaths) -> (AppSettings, Vec<String>) {
    let mut warnings = Vec::new();
    match fsutil::read_optional_string(&paths.settings_file) {
        Ok(Some(content)) => match toml::from_str::<AppSettings>(&content) {
            Ok(settings) => (settings, warnings),
            Err(e) => {
                warnings.push(format!(
                    "settings.toml could not be parsed ({e}); using defaults."
                ));
                (AppSettings::default(), warnings)
            }
        },
        Ok(None) => (AppSettings::default(), warnings),
        Err(e) => {
            warnings.push(format!(
                "settings.toml could not be read ({e}); using defaults."
            ));
            (AppSettings::default(), warnings)
        }
    }
}

pub fn save_settings(paths: &AppPaths, settings: &AppSettings) -> Result<(), ServiceError> {
    paths.ensure_dirs()?;
    let content = toml::to_string_pretty(settings)
        .map_err(|e| ServiceError::Settings(format!("could not serialize settings: {e}")))?;
    fsutil::atomic_write_bytes(&paths.settings_file, content.as_bytes(), 0o600)?;
    Ok(())
}

pub fn save_state_raw(paths: &AppPaths, content: &str) -> Result<(), ServiceError> {
    paths.ensure_dirs()?;
    fsutil::atomic_write_bytes(&paths.state_file, content.as_bytes(), 0o600)?;
    Ok(())
}
