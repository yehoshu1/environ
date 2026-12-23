//! XDG paths used by Environ.
//!
//! Tests never use `from_env`; they use `from_roots` with a temporary home so the real
//! user configuration is never touched.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use environ_core::TargetContext;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub home: PathBuf,
    pub xdg_config_home: PathBuf,
    pub config_dir: PathBuf,
    pub state_dir: PathBuf,
    pub state_file: PathBuf,
    pub settings_file: PathBuf,
    pub generated_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub pending_restarts_file: PathBuf,
    pub logs_dir: PathBuf,
    /// Environment captured at startup, used only for target resolution (ZDOTDIR, ENV, ...).
    pub env_hints: BTreeMap<String, String>,
}

impl AppPaths {
    /// Standard XDG paths for the current user.
    pub fn from_env() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let xdg_state = std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("state"));

        let mut env_hints = BTreeMap::new();
        for key in [
            "SHELL",
            "ZDOTDIR",
            "ENV",
            "BASH_ENV",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
        ] {
            if let Ok(value) = std::env::var(key)
                && !value.is_empty()
            {
                env_hints.insert(key.to_string(), value);
            }
        }

        Self::from_roots_with_env(home, xdg_config, xdg_state, env_hints)
    }

    /// Isolated paths under `home`, with XDG config/state redirected into `home`.
    pub fn for_test_home(home: impl AsRef<Path>) -> Self {
        let home = home.as_ref().to_path_buf();
        let xdg_config = home.join(".config");
        let xdg_state = home.join(".local").join("state");
        Self::from_roots_with_env(home, xdg_config, xdg_state, BTreeMap::new())
    }

    /// Explicit roots: config files live in `<config_root>/environ`, state in `<state_root>/environ`.
    pub fn from_roots(
        home: impl AsRef<Path>,
        config_root: impl AsRef<Path>,
        state_root: impl AsRef<Path>,
    ) -> Self {
        Self::from_roots_with_env(
            home.as_ref().to_path_buf(),
            config_root.as_ref().to_path_buf(),
            state_root.as_ref().to_path_buf(),
            BTreeMap::new(),
        )
    }

    fn from_roots_with_env(
        home: PathBuf,
        xdg_config_home: PathBuf,
        state_root: PathBuf,
        env_hints: BTreeMap<String, String>,
    ) -> Self {
        let config_dir = xdg_config_home.join("environ");
        let state_dir = state_root.join("environ");
        Self {
            state_file: config_dir.join("state.toml"),
            settings_file: config_dir.join("settings.toml"),
            generated_dir: config_dir.join("generated"),
            backups_dir: state_dir.join("backups"),
            pending_restarts_file: state_dir.join("pending_restarts.toml"),
            logs_dir: state_dir.join("logs"),
            config_dir,
            state_dir,
            home,
            xdg_config_home,
            env_hints,
        }
    }

    pub fn target_context(&self) -> TargetContext {
        TargetContext {
            home: self.home.clone(),
            xdg_config_home: self.xdg_config_home.clone(),
            env: self.env_hints.clone(),
        }
    }

    pub fn generated_path(&self, shell: environ_core::ShellId) -> PathBuf {
        self.generated_dir.join(shell.generated_filename())
    }

    /// Creates the app's own directories with private permissions (0700).
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.config_dir,
            &self.state_dir,
            &self.generated_dir,
            &self.backups_dir,
            &self.logs_dir,
        ] {
            crate::fsutil::create_dir_all_private(dir)?;
        }
        Ok(())
    }
}
