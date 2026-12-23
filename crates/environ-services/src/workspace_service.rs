//! Service façade used by the GPUI application and headless integration tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use environ_core::{
    APP_VERSION, AppSettings, AppliedInfo, ApplyPlan, ApplyReceipt, DetectedKind, EnvironmentState,
    LaunchPlan, LaunchReceipt, LauncherStatus, PendingRestart, RestartError, ShellId,
    ShellRestarter, TargetCandidate, now_rfc3339, resolve_for_shell,
};
use environ_shells::{adapter, markers::contains_any_marker};

use crate::backup::{TransactionSummary, list_transactions, recover_interrupted};
use crate::error::{ApplyError, ServiceError};
use crate::fsutil;
use crate::paths::AppPaths;
use crate::planner::{MAX_DOTFILE_BYTES, build_plan as planner_build_plan};
use crate::restart::{PendingRestartStore, SystemShellRestarter, find_program};
use crate::state_store::{fingerprint_file, load_settings, load_state, save_settings};
use crate::transaction::apply_plan;

#[derive(Debug, Clone)]
pub struct ShellDetection {
    pub shell: ShellId,
    pub display_name: &'static str,
    pub installed: bool,
    pub binary: Option<PathBuf>,
    pub targets: Vec<TargetCandidate>,
}

#[derive(Debug, Clone)]
pub struct ImportEntry {
    pub file: PathBuf,
    pub line: usize,
    pub raw: String,
    pub name: String,
    pub operation: environ_core::Operation,
    pub value: Option<String>,
    pub kind: DetectedKind,
}

#[derive(Debug, Clone)]
pub struct ImportReport {
    pub shell: ShellId,
    pub files_scanned: Vec<PathBuf>,
    pub entries: Vec<ImportEntry>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct VerifyReport {
    pub shell: ShellId,
    pub success: bool,
    pub variables: BTreeMap<String, String>,
    pub command: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct Bootstrap {
    pub working: EnvironmentState,
    pub baseline: EnvironmentState,
    pub revision: u64,
    pub applied: Option<AppliedInfo>,
    pub settings: AppSettings,
    pub detection: Vec<ShellDetection>,
    pub default_shell: Option<ShellId>,
    pub pending_restarts: Vec<PendingRestart>,
    pub drift: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub onboarding: bool,
    pub paths: AppPaths,
    pub launcher_status: LauncherStatus,
}

#[derive(Clone)]
pub struct WorkspaceService {
    paths: AppPaths,
    restarter: Arc<dyn ShellRestarter>,
    pending: PendingRestartStore,
}

impl WorkspaceService {
    pub fn new(paths: AppPaths) -> Self {
        let pending = PendingRestartStore::from_paths(&paths);
        Self {
            paths,
            restarter: Arc::new(SystemShellRestarter::new()),
            pending,
        }
    }

    /// Constructor for tests and headless flows that need a fake launcher.
    pub fn with_restarter(paths: AppPaths, restarter: Arc<dyn ShellRestarter>) -> Self {
        let pending = PendingRestartStore::from_paths(&paths);
        Self {
            paths,
            restarter,
            pending,
        }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn restarter(&self) -> Arc<dyn ShellRestarter> {
        Arc::clone(&self.restarter)
    }

    pub fn pending_store(&self) -> &PendingRestartStore {
        &self.pending
    }

    pub fn target_context(&self) -> environ_core::TargetContext {
        self.paths.target_context()
    }

    /// Recovers interrupted transactions, loads state/settings/detection and computes drift.
    pub fn bootstrap(&self) -> Result<Bootstrap, ServiceError> {
        let mut warnings = Vec::new();
        let recovered = recover_interrupted(&self.paths);
        for id in &recovered {
            warnings.push(format!(
                "Recovered an interrupted transaction ({id}) and restored the previous files."
            ));
        }

        let loaded = load_state(&self.paths)?;
        let (settings, settings_warnings) = load_settings(&self.paths);
        warnings.extend(settings_warnings);

        let baseline = loaded.persisted.environment();
        let applied = loaded.persisted.applied.clone();
        let default_shell = self
            .paths
            .env_hints
            .get("SHELL")
            .and_then(|s| ShellId::parse(s));

        let mut working = baseline.clone();
        if working.active_shell.is_none() {
            working.active_shell =
                default_shell.or_else(|| baseline.enabled_shells().first().copied());
        }

        let pending_restarts = self.pending.load();
        let drift = compute_drift(&self.paths, applied.as_ref());

        let detection = self.detect_shells();
        let onboarding = baseline.enabled_shells().is_empty();

        Ok(Bootstrap {
            working,
            baseline,
            revision: loaded.persisted.revision,
            applied,
            settings,
            detection,
            default_shell,
            pending_restarts,
            drift,
            warnings,
            onboarding,
            paths: self.paths.clone(),
            launcher_status: self.restarter.launcher_status(),
        })
    }

    /// Reloads baseline/disk data but keeps the caller's draft as the working copy.
    pub fn refresh_preserving_working(
        &self,
        working: &EnvironmentState,
    ) -> Result<Bootstrap, ServiceError> {
        let mut b = self.bootstrap()?;
        b.working = working.clone();
        Ok(b)
    }

    pub fn detect_shells(&self) -> Vec<ShellDetection> {
        let ctx = self.target_context();
        ShellId::ALL
            .iter()
            .map(|shell| {
                let adapter = adapter(*shell);
                let binary = adapter
                    .launch_binaries()
                    .iter()
                    .find_map(|name| find_program(name));
                ShellDetection {
                    shell: *shell,
                    display_name: adapter.display_name(),
                    installed: binary.is_some(),
                    binary,
                    targets: adapter.known_targets(&ctx),
                }
            })
            .collect()
    }

    pub fn default_targets_for(&self, shell: ShellId) -> Vec<PathBuf> {
        adapter(shell).default_targets(&self.target_context())
    }

    pub fn build_plan(&self, working: &EnvironmentState) -> Result<ApplyPlan, ServiceError> {
        planner_build_plan(&self.paths, working)
    }

    pub fn apply(&self, plan: &ApplyPlan) -> Result<ApplyReceipt, ApplyError> {
        let (settings, _) = load_settings(&self.paths);
        let receipt = apply_plan(&self.paths, plan, &settings)?;
        // A disabled shell can never be restarted to pick up environment changes.
        let pending = self.pending.load();
        let stale: Vec<ShellId> = pending
            .iter()
            .map(|p| p.shell)
            .filter(|s| !receipt.state.is_enabled(*s))
            .collect();
        if !stale.is_empty() {
            let _ = self.pending.clear_many(&stale);
        }
        Ok(receipt)
    }

    pub fn scan_imports(&self, shell: ShellId, working: &EnvironmentState) -> ImportReport {
        let adapter = adapter(shell);
        let ctx = self.target_context();
        let mut files: Vec<PathBuf> = adapter
            .known_targets(&ctx)
            .into_iter()
            .map(|c| c.path)
            .collect();
        for target in working.targets(shell) {
            if !files.contains(target) {
                files.push(target.clone());
            }
        }
        let mut files_scanned = Vec::new();
        let mut entries = Vec::new();
        let mut warnings = Vec::new();
        for file in files {
            let bytes = match fsutil::read_optional(&file) {
                Ok(Some(b)) => b,
                Ok(None) => continue,
                Err(e) => {
                    warnings.push(format!("{} could not be read: {e}", file.display()));
                    continue;
                }
            };
            if bytes.len() > MAX_DOTFILE_BYTES {
                warnings.push(format!(
                    "{} was skipped because it is larger than 2 MiB.",
                    file.display()
                ));
                continue;
            }
            let Ok(content) = String::from_utf8(bytes) else {
                warnings.push(format!(
                    "{} was skipped because it is not valid UTF-8.",
                    file.display()
                ));
                continue;
            };
            files_scanned.push(file.clone());
            let result = adapter.scan(&environ_core::ScannedFile {
                path: file.clone(),
                content,
            });
            for e in result.entries {
                entries.push(ImportEntry {
                    file: e.file,
                    line: e.line,
                    raw: e.raw,
                    name: e.name,
                    operation: e.operation,
                    value: e.value,
                    kind: e.kind,
                });
            }
        }
        entries.sort_by(|a, b| {
            a.file
                .cmp(&b.file)
                .then(a.line.cmp(&b.line))
                .then(a.name.cmp(&b.name))
        });
        ImportReport {
            shell,
            files_scanned,
            entries,
            warnings,
        }
    }

    /// Runs the adapter's generated snippet in a clean probe environment and reads back the
    /// exported environment. Does not source any user rc file.
    pub fn verify_snippet(
        &self,
        shell: ShellId,
        working: &EnvironmentState,
    ) -> Result<VerifyReport, ServiceError> {
        let adapter = adapter(shell);
        let vars = resolve_for_shell(working, shell);
        let snippet = adapter
            .render_snippet(&vars, APP_VERSION)
            .map_err(|e| ServiceError::Adapter(e.to_string()))?;
        let dir = tempfile::tempdir().map_err(|e| ServiceError::Io(e.to_string()))?;
        let generated = dir.path().join(shell.generated_filename());
        std::fs::write(&generated, snippet.as_bytes())
            .map_err(|e| ServiceError::Io(e.to_string()))?;
        let probe = adapter.probe_command(&generated);
        let command_display = format!("{} {}", probe.program, probe.args.join(" "));
        let program = find_program(&probe.program).unwrap_or_else(|| PathBuf::from(&probe.program));
        let mut command = Command::new(&program);
        command
            .args(&probe.args)
            .env_clear()
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("TERM", "dumb")
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(c) => c,
            Err(e) => {
                return Ok(VerifyReport {
                    shell,
                    success: false,
                    variables: BTreeMap::new(),
                    command: command_display,
                    detail: format!("Could not start {}: {e}", probe.program),
                });
            }
        };
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if start.elapsed() > Duration::from_secs(5) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Ok(VerifyReport {
                            shell,
                            success: false,
                            variables: BTreeMap::new(),
                            command: command_display,
                            detail: "The probe timed out after 5 seconds.".to_string(),
                        });
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => {
                    return Ok(VerifyReport {
                        shell,
                        success: false,
                        variables: BTreeMap::new(),
                        command: command_display,
                        detail: format!("Probe wait failed: {e}"),
                    });
                }
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|e| ServiceError::Io(e.to_string()))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let excerpt: String = stderr.chars().take(400).collect();
            return Ok(VerifyReport {
                shell,
                success: false,
                variables: BTreeMap::new(),
                command: command_display,
                detail: format!("Shell exited with {}: {}", output.status, excerpt.trim()),
            });
        }
        let mut variables = BTreeMap::new();
        for entry in output.stdout.split(|b| *b == 0) {
            if entry.is_empty() {
                continue;
            }
            let lossy = String::from_utf8_lossy(entry);
            if let Some((k, v)) = lossy.split_once('=') {
                variables.insert(k.to_string(), v.to_string());
            }
        }
        Ok(VerifyReport {
            shell,
            success: true,
            variables,
            command: command_display,
            detail: "Generated snippet sourced cleanly.".to_string(),
        })
    }

    pub fn pending_restarts(&self) -> Vec<PendingRestart> {
        self.pending.load()
    }

    pub fn mark_restart_later(
        &self,
        shells: &[ShellId],
        transaction_id: &str,
    ) -> Result<Vec<PendingRestart>, ServiceError> {
        self.pending
            .mark_later(shells, transaction_id, &now_rfc3339())
    }

    pub fn clear_pending_restart(
        &self,
        shell: ShellId,
    ) -> Result<Vec<PendingRestart>, ServiceError> {
        self.pending.clear(shell)
    }

    pub fn clear_pending_restarts(
        &self,
        shells: &[ShellId],
    ) -> Result<Vec<PendingRestart>, ServiceError> {
        self.pending.clear_many(shells)
    }

    pub fn clear_all_pending_restarts(&self) -> Result<Vec<PendingRestart>, ServiceError> {
        self.pending.clear_all()
    }

    pub fn plan_launch(
        &self,
        shell: ShellId,
        targets: &[PathBuf],
    ) -> Result<LaunchPlan, RestartError> {
        self.restarter.plan_launch(shell, targets)
    }

    pub fn launch(&self, plan: &LaunchPlan) -> Result<LaunchReceipt, RestartError> {
        self.restarter.launch(plan)
    }

    pub fn launcher_status(&self) -> LauncherStatus {
        self.restarter.launcher_status()
    }

    pub fn history(&self) -> Result<Vec<TransactionSummary>, ServiceError> {
        list_transactions(&self.paths)
    }

    /// Builds a normal previewable plan that restores the library and managed files
    /// from the before-state of a completed transaction.
    pub fn build_restore_plan(&self, transaction_id: &str) -> Result<ApplyPlan, ServiceError> {
        let dir = self.paths.backups_dir.join(transaction_id);
        let manifest = crate::backup::read_manifest(&dir)?;
        let state_backup = manifest
            .files
            .iter()
            .find(|f| f.path == self.paths.state_file)
            .ok_or_else(|| {
                ServiceError::State("backup manifest does not include state.toml".into())
            })?;
        if !state_backup.existed {
            return Err(ServiceError::State(
                "that transaction was the first apply, so there is no earlier library to restore"
                    .into(),
            ));
        }
        let name = state_backup.backup_name.as_ref().ok_or_else(|| {
            ServiceError::State("backup manifest is missing the state snapshot".into())
        })?;
        let bytes = std::fs::read(dir.join(name))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| ServiceError::State("archived state.toml is not valid UTF-8".into()))?;
        let persisted = crate::state_store::parse_state(&text)?;
        let env = persisted.environment();
        planner_build_plan(&self.paths, &env)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), ServiceError> {
        save_settings(&self.paths, settings)
    }

    pub fn load_settings(&self) -> (AppSettings, Vec<String>) {
        load_settings(&self.paths)
    }
}

fn compute_drift(paths: &AppPaths, applied: Option<&AppliedInfo>) -> Vec<PathBuf> {
    let Some(applied) = applied else {
        return Vec::new();
    };
    let mut drift = Vec::new();
    for (path, hash) in &applied.files {
        let path_buf = PathBuf::from(path);
        match fingerprint_file(Path::new(path)) {
            Ok(fp) if fp.existed && &fp.sha256 == hash => {}
            _ => drift.push(path_buf),
        }
    }
    drift.sort();
    let _ = paths;
    drift
}

/// Whether a startup target already contains the Environ loader marker.
pub fn target_has_loader(path: &Path) -> bool {
    fsutil::read_optional_string(path)
        .ok()
        .flatten()
        .map(|c| contains_any_marker(&c))
        .unwrap_or(false)
}
