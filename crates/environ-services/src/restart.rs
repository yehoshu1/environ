//! Post-apply restart support: pending-restart store and safe fresh-terminal launching.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use environ_core::{
    LaunchPlan, LaunchReceipt, LauncherStatus, PendingRestart, RestartError, ShellAdapter, ShellId,
    ShellRestarter,
};
use environ_shells::adapter;
use serde::{Deserialize, Serialize};

use crate::error::ServiceError;
use crate::fsutil;
use crate::paths::AppPaths;

// ---------------------------------------------------------------------------
// Pending restart store
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PendingFile {
    #[serde(default = "default_schema")]
    schema_version: u32,
    #[serde(default)]
    pending: Vec<PendingRestart>,
}

fn default_schema() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct PendingRestartStore {
    path: PathBuf,
}

impl PendingRestartStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn from_paths(paths: &AppPaths) -> Self {
        Self::new(paths.pending_restarts_file.clone())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads pending restarts. A corrupt file is renamed aside and treated as empty.
    pub fn load(&self) -> Vec<PendingRestart> {
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(_) => return Vec::new(),
        };
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(_) => {
                self.quarantine_corrupt();
                return Vec::new();
            }
        };
        match toml::from_str::<PendingFile>(&text) {
            Ok(file) => {
                let mut pending = file.pending;
                pending.retain(|p| ShellId::ALL.contains(&p.shell));
                pending.sort_by_key(|p| p.shell);
                pending.dedup_by_key(|p| p.shell);
                pending
            }
            Err(_) => {
                self.quarantine_corrupt();
                Vec::new()
            }
        }
    }

    fn quarantine_corrupt(&self) {
        let backup = self.path.with_extension("toml.corrupt");
        let _ = std::fs::rename(&self.path, backup);
    }

    pub fn save(&self, pending: &[PendingRestart]) -> Result<(), ServiceError> {
        if let Some(parent) = self.path.parent() {
            fsutil::create_dir_all_private(parent)?;
        }
        if pending.is_empty() {
            fsutil::remove_file_if_exists(&self.path)?;
            return Ok(());
        }
        let file = PendingFile {
            schema_version: 1,
            pending: pending.to_vec(),
        };
        let text = toml::to_string_pretty(&file).map_err(|e| {
            ServiceError::State(format!("could not serialize pending restarts: {e}"))
        })?;
        fsutil::atomic_write_bytes(&self.path, text.as_bytes(), 0o600)?;
        Ok(())
    }

    pub fn mark_later(
        &self,
        shells: &[ShellId],
        transaction_id: &str,
        since: &str,
    ) -> Result<Vec<PendingRestart>, ServiceError> {
        let mut pending = self.load();
        for shell in ShellId::ALL {
            if !shells.contains(&shell) {
                continue;
            }
            pending.retain(|p| p.shell != shell);
            pending.push(PendingRestart {
                shell,
                transaction_id: transaction_id.to_string(),
                since: since.to_string(),
            });
        }
        pending.sort_by_key(|p| p.shell);
        self.save(&pending)?;
        Ok(pending)
    }

    pub fn clear(&self, shell: ShellId) -> Result<Vec<PendingRestart>, ServiceError> {
        self.clear_many(&[shell])
    }

    pub fn clear_many(&self, shells: &[ShellId]) -> Result<Vec<PendingRestart>, ServiceError> {
        let mut pending = self.load();
        pending.retain(|p| !shells.contains(&p.shell));
        self.save(&pending)?;
        Ok(pending)
    }

    pub fn clear_all(&self) -> Result<Vec<PendingRestart>, ServiceError> {
        self.save(&[])?;
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------
// Path and terminal discovery
// ---------------------------------------------------------------------------

pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    executable_on_path(name, None)
}

fn executable_on_path(name: &str, path_var: Option<&OsString>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    if name.contains('/') {
        let p = PathBuf::from(name);
        let meta = std::fs::metadata(&p).ok()?;
        if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
            return std::fs::canonicalize(&p).ok().or(Some(p));
        }
        return None;
    }
    let path = match path_var {
        Some(v) => v.clone(),
        None => std::env::var_os("PATH")
            .unwrap_or_else(|| OsString::from("/usr/local/bin:/usr/bin:/bin")),
    };
    for dir in std::env::split_paths(&path) {
        let candidate = if dir.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            dir.join(name)
        };
        let Ok(meta) = std::fs::metadata(&candidate) else {
            continue;
        };
        if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
            let absolute = if candidate.is_absolute() {
                candidate
            } else {
                std::env::current_dir().unwrap_or_default().join(candidate)
            };
            return Some(std::fs::canonicalize(&absolute).unwrap_or(absolute));
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TerminalStyle {
    /// `<terminal> -- <shell> <args...>`
    DashDash,
    /// `<terminal> -e <shell> <args...>`
    DashE,
    /// `<terminal> -x <shell> <args...>`
    XArgs,
    /// `<terminal> <shell> <args...>`
    Plain,
    /// `<terminal> start -- <shell> <args...>`
    StartDash,
}

#[derive(Debug, Clone, Copy)]
struct TerminalSpec {
    program: &'static str,
    style: TerminalStyle,
}

/// Known emulator table. Only terminals with verified fixed argument conventions are listed.
const TERMINALS: &[TerminalSpec] = &[
    TerminalSpec {
        program: "konsole",
        style: TerminalStyle::DashE,
    },
    TerminalSpec {
        program: "xterm",
        style: TerminalStyle::DashE,
    },
    TerminalSpec {
        program: "kitty",
        style: TerminalStyle::Plain,
    },
    TerminalSpec {
        program: "alacritty",
        style: TerminalStyle::DashE,
    },
    TerminalSpec {
        program: "foot",
        style: TerminalStyle::DashDash,
    },
    TerminalSpec {
        program: "wezterm",
        style: TerminalStyle::StartDash,
    },
    TerminalSpec {
        program: "kgx",
        style: TerminalStyle::DashDash,
    },
    TerminalSpec {
        program: "ptyxis",
        style: TerminalStyle::DashDash,
    },
    TerminalSpec {
        program: "gnome-terminal",
        style: TerminalStyle::DashDash,
    },
    TerminalSpec {
        program: "xfce4-terminal",
        style: TerminalStyle::XArgs,
    },
    TerminalSpec {
        program: "tilix",
        style: TerminalStyle::DashE,
    },
    TerminalSpec {
        program: "terminator",
        style: TerminalStyle::XArgs,
    },
    TerminalSpec {
        program: "qterminal",
        style: TerminalStyle::DashE,
    },
    TerminalSpec {
        program: "lxterminal",
        style: TerminalStyle::DashE,
    },
];

fn terminal_args(
    spec: &TerminalSpec,
    shell_binary: &Path,
    shell_args: &[OsString],
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    match spec.style {
        TerminalStyle::DashDash => args.push(OsString::from("--")),
        TerminalStyle::DashE => args.push(OsString::from("-e")),
        TerminalStyle::XArgs => args.push(OsString::from("-x")),
        TerminalStyle::Plain => {}
        TerminalStyle::StartDash => {
            args.push(OsString::from("start"));
            args.push(OsString::from("--"));
        }
    }
    args.push(shell_binary.as_os_str().to_os_string());
    args.extend(shell_args.iter().cloned());
    args
}

fn display_command(shell_binary: &Path, shell_args: &[OsString]) -> String {
    let mut out = shell_binary.display().to_string();
    for arg in shell_args {
        out.push(' ');
        out.push_str(&arg.to_string_lossy());
    }
    out
}

/// Real launcher: `xdg-terminal-exec` first, then the verified known-emulator table.
#[derive(Debug, Clone)]
pub struct SystemShellRestarter {
    /// Optional PATH override, used by tests. Production uses the process PATH.
    path_override: Option<OsString>,
}

impl Default for SystemShellRestarter {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemShellRestarter {
    pub fn new() -> Self {
        Self {
            path_override: None,
        }
    }

    /// Creates a restarter that discovers tools on a custom PATH (for tests).
    pub fn with_path(path: impl Into<OsString>) -> Self {
        Self {
            path_override: Some(path.into()),
        }
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        executable_on_path(name, self.path_override.as_ref())
    }

    fn xdg_terminal_exec(&self) -> Option<PathBuf> {
        self.find("xdg-terminal-exec")
    }

    fn find_shell(&self, adapter: &dyn ShellAdapter) -> Option<PathBuf> {
        adapter
            .launch_binaries()
            .iter()
            .find_map(|name| self.find(name))
    }

    fn find_terminal(&self) -> Option<(PathBuf, &'static TerminalSpec)> {
        TERMINALS
            .iter()
            .find_map(|spec| self.find(spec.program).map(|p| (p, spec)))
    }
}

impl ShellRestarter for SystemShellRestarter {
    fn launcher_status(&self) -> LauncherStatus {
        LauncherStatus {
            xdg_terminal_exec: self.xdg_terminal_exec(),
            terminals: TERMINALS
                .iter()
                .filter_map(|spec| self.find(spec.program).map(|_| spec.program.to_string()))
                .collect(),
        }
    }

    fn plan_launch(&self, shell: ShellId, targets: &[PathBuf]) -> Result<LaunchPlan, RestartError> {
        let adapter = adapter(shell);
        let shell_binary = self
            .find_shell(adapter)
            .ok_or(RestartError::ShellNotInstalled { shell })?;
        let shell_args = adapter.fresh_session_args(targets);
        let display = display_command(&shell_binary, &shell_args);

        if let Some(xdg) = self.xdg_terminal_exec() {
            let mut terminal_args: Vec<OsString> = vec![OsString::from("--")];
            terminal_args.push(shell_binary.as_os_str().to_os_string());
            terminal_args.extend(shell_args.iter().cloned());
            return Ok(LaunchPlan {
                shell,
                shell_binary,
                shell_args,
                terminal_program: xdg,
                terminal_args,
                display_command: display,
            });
        }

        let Some((terminal_program, spec)) = self.find_terminal() else {
            return Err(RestartError::NoTerminal);
        };
        let terminal_args = terminal_args(spec, &shell_binary, &shell_args);
        Ok(LaunchPlan {
            shell,
            shell_binary,
            shell_args,
            terminal_program,
            terminal_args,
            display_command: display,
        })
    }

    fn launch(&self, plan: &LaunchPlan) -> Result<LaunchReceipt, RestartError> {
        if plan.terminal_program.as_os_str().is_empty() || plan.shell_binary.as_os_str().is_empty()
        {
            return Err(RestartError::InvalidPlan("missing program path".into()));
        }
        let mut child = Command::new(&plan.terminal_program)
            .args(&plan.terminal_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| RestartError::LaunchFailed {
                program: plan.terminal_program.clone(),
                message: e.to_string(),
            })?;

        let mut stderr = child.stderr.take();
        // Give the terminal a short liveness window so immediate failures are reported.
        for _ in 0..12 {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(LaunchReceipt {
                            shell: plan.shell,
                            display_command: plan.display_command.clone(),
                        });
                    }
                    let mut message = String::new();
                    if let Some(mut pipe) = stderr.take() {
                        let mut buf = Vec::new();
                        let _ = pipe.read_to_end(&mut buf);
                        message = String::from_utf8_lossy(&buf).trim().to_string();
                    }
                    if message.len() > 500 {
                        message.truncate(500);
                        message.push('…');
                    }
                    return Err(RestartError::TerminalFailed {
                        program: plan.terminal_program.clone(),
                        code: status.code(),
                        stderr: message,
                    });
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    return Err(RestartError::LaunchFailed {
                        program: plan.terminal_program.clone(),
                        message: e.to_string(),
                    });
                }
            }
        }

        // Still running: drain stderr and reap the child in the background so no zombie
        // accumulates and the terminal cannot block on a full stderr pipe.
        std::thread::spawn(move || {
            if let Some(mut pipe) = stderr.take() {
                let mut sink = Vec::new();
                let _ = pipe.read_to_end(&mut sink);
            }
            let _ = child.wait();
        });

        Ok(LaunchReceipt {
            shell: plan.shell,
            display_command: plan.display_command.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write_executable(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn pending_store_lifecycle() {
        let tmp = tempfile::tempdir().unwrap();
        let store = PendingRestartStore::new(tmp.path().join("pending_restarts.toml"));
        assert!(store.load().is_empty());
        let pending = store
            .mark_later(
                &[ShellId::Fish, ShellId::Bash],
                "txn1",
                "2026-12-21T00:00:00Z",
            )
            .unwrap();
        assert_eq!(
            pending.iter().map(|p| p.shell).collect::<Vec<_>>(),
            vec![ShellId::Bash, ShellId::Fish]
        );
        assert_eq!(store.load().len(), 2);
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);

        let pending = store.clear(ShellId::Bash).unwrap();
        assert_eq!(
            pending.iter().map(|p| p.shell).collect::<Vec<_>>(),
            vec![ShellId::Fish]
        );
        // Marking again refreshes the timestamp/transaction.
        store
            .mark_later(&[ShellId::Fish], "txn2", "2026-12-22T00:00:00Z")
            .unwrap();
        let pending = store.load();
        assert_eq!(pending[0].transaction_id, "txn2");
        store.clear_all().unwrap();
        assert!(!store.path().exists());
    }

    #[test]
    fn corrupt_pending_file_is_quarantined() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pending_restarts.toml");
        std::fs::write(&path, "not = [valid").unwrap();
        let store = PendingRestartStore::new(&path);
        assert!(store.load().is_empty());
        assert!(!path.exists());
        assert!(tmp.path().join("pending_restarts.toml.corrupt").exists());
    }

    #[test]
    fn plan_launch_prefers_xdg_terminal_exec() {
        let tmp = tempfile::tempdir().unwrap();
        write_executable(tmp.path(), "xdg-terminal-exec");
        write_executable(tmp.path(), "xterm");
        write_executable(tmp.path(), "bash");
        let path_var: OsString = std::env::join_paths([tmp.path()]).unwrap();
        let restarter = SystemShellRestarter::with_path(path_var);
        let plan = restarter
            .plan_launch(ShellId::Bash, &[tmp.path().join(".bashrc")])
            .unwrap();
        assert_eq!(
            plan.terminal_program.file_name().unwrap(),
            "xdg-terminal-exec"
        );
        assert_eq!(plan.terminal_args[0], OsString::from("--"));
        assert_eq!(plan.terminal_args[1], plan.shell_binary.as_os_str());
        assert!(plan.shell_args.is_empty(), "interactive .bashrc uses no -l");
        assert!(plan.display_command.ends_with("bash"));

        // Login target flips to -l.
        let plan_login = restarter
            .plan_launch(ShellId::Bash, &[tmp.path().join(".profile")])
            .unwrap();
        assert_eq!(plan_login.shell_args, vec![OsString::from("-l")]);
        assert!(plan_login.display_command.ends_with("bash -l"));
    }

    #[test]
    fn plan_launch_falls_back_to_known_terminal() {
        let tmp = tempfile::tempdir().unwrap();
        write_executable(tmp.path(), "xterm");
        write_executable(tmp.path(), "bash");
        let path_var: OsString = std::env::join_paths([tmp.path()]).unwrap();
        let restarter = SystemShellRestarter::with_path(path_var);
        let plan = restarter
            .plan_launch(ShellId::Bash, &[tmp.path().join(".bashrc")])
            .unwrap();
        assert_eq!(plan.terminal_program.file_name().unwrap(), "xterm");
        assert_eq!(plan.terminal_args[0], OsString::from("-e"));
    }

    #[test]
    fn plan_launch_reports_missing_terminal_and_shell() {
        let tmp = tempfile::tempdir().unwrap();
        // No terminal and no shell on PATH.
        let restarter = SystemShellRestarter::with_path(OsString::from(tmp.path()));
        assert_eq!(
            restarter.plan_launch(ShellId::Bash, &[]).unwrap_err(),
            RestartError::ShellNotInstalled {
                shell: ShellId::Bash
            }
        );
    }

    #[test]
    fn launch_reports_immediate_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("fake-terminal");
        std::fs::write(&fake, "#!/bin/sh\necho boom >&2\nexit 3\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let plan = LaunchPlan {
            shell: ShellId::Bash,
            shell_binary: PathBuf::from("/usr/bin/bash"),
            shell_args: vec![],
            terminal_program: fake,
            terminal_args: vec![],
            display_command: "/usr/bin/bash".into(),
        };
        let restarter = SystemShellRestarter::new();
        match restarter.launch(&plan).unwrap_err() {
            RestartError::TerminalFailed { stderr, .. } => assert!(stderr.contains("boom")),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn launch_succeeds_for_fast_clean_exit() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("fake-terminal");
        std::fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let plan = LaunchPlan {
            shell: ShellId::Bash,
            shell_binary: PathBuf::from("/usr/bin/bash"),
            shell_args: vec![],
            terminal_program: fake,
            terminal_args: vec![],
            display_command: "/usr/bin/bash".into(),
        };
        let receipt = SystemShellRestarter::new().launch(&plan).unwrap();
        assert_eq!(receipt.shell, ShellId::Bash);
    }
}
