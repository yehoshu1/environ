//! Core domain types shared by every Environ crate.
//!
//! This crate is deliberately free of file-system, process and UI concerns:
//! everything here is deterministic data and small pure helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Every shell supported by Environ v1.0. No shell is optional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellId {
    Bash,
    Zsh,
    Fish,
    Sh,
    Ksh,
    Tcsh,
    Csh,
    Pwsh,
    Nu,
    Elvish,
    Xonsh,
}

impl ShellId {
    pub const ALL: [ShellId; 11] = [
        ShellId::Bash,
        ShellId::Zsh,
        ShellId::Fish,
        ShellId::Sh,
        ShellId::Ksh,
        ShellId::Tcsh,
        ShellId::Csh,
        ShellId::Pwsh,
        ShellId::Nu,
        ShellId::Elvish,
        ShellId::Xonsh,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ShellId::Bash => "bash",
            ShellId::Zsh => "zsh",
            ShellId::Fish => "fish",
            ShellId::Sh => "sh",
            ShellId::Ksh => "ksh",
            ShellId::Tcsh => "tcsh",
            ShellId::Csh => "csh",
            ShellId::Pwsh => "pwsh",
            ShellId::Nu => "nu",
            ShellId::Elvish => "elvish",
            ShellId::Xonsh => "xonsh",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            ShellId::Bash => "bash",
            ShellId::Zsh => "zsh",
            ShellId::Fish => "fish",
            ShellId::Sh => "sh / dash",
            ShellId::Ksh => "ksh",
            ShellId::Tcsh => "tcsh",
            ShellId::Csh => "csh",
            ShellId::Pwsh => "PowerShell",
            ShellId::Nu => "Nushell",
            ShellId::Elvish => "Elvish",
            ShellId::Xonsh => "Xonsh",
        }
    }

    /// Short two-character monogram used in the sidebar when no icon exists.
    pub const fn monogram(self) -> &'static str {
        match self {
            ShellId::Bash => "ba",
            ShellId::Zsh => "zs",
            ShellId::Fish => "fi",
            ShellId::Sh => "sh",
            ShellId::Ksh => "ks",
            ShellId::Tcsh => "tc",
            ShellId::Csh => "cs",
            ShellId::Pwsh => "pw",
            ShellId::Nu => "nu",
            ShellId::Elvish => "el",
            ShellId::Xonsh => "xo",
        }
    }

    pub const fn generated_filename(self) -> &'static str {
        match self {
            ShellId::Bash => "bash.sh",
            ShellId::Zsh => "zsh.zsh",
            ShellId::Fish => "fish.fish",
            ShellId::Sh => "sh.sh",
            ShellId::Ksh => "ksh.ksh",
            ShellId::Tcsh => "tcsh.tcsh",
            ShellId::Csh => "csh.csh",
            ShellId::Pwsh => "pwsh.ps1",
            ShellId::Nu => "nu.nu",
            ShellId::Elvish => "elvish.elv",
            ShellId::Xonsh => "xonsh.xsh",
        }
    }

    pub const fn env_key(self) -> &'static str {
        match self {
            ShellId::Bash => "bash",
            ShellId::Zsh => "zsh",
            ShellId::Fish => "fish",
            ShellId::Sh => "sh",
            ShellId::Ksh => "ksh",
            ShellId::Tcsh => "tcsh",
            ShellId::Csh => "csh",
            ShellId::Pwsh => "pwsh",
            ShellId::Nu => "nu",
            ShellId::Elvish => "elvish",
            ShellId::Xonsh => "xonsh",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        let lower = value.trim().to_ascii_lowercase();
        let lower = lower.rsplit('/').next().unwrap_or(lower.as_str());
        Self::ALL.into_iter().find(|shell| shell.as_str() == lower)
    }
}

impl std::fmt::Display for ShellId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    #[default]
    Set,
    Prepend,
    Append,
    Unset,
}

impl Operation {
    pub const ALL: [Operation; 4] = [
        Operation::Set,
        Operation::Prepend,
        Operation::Append,
        Operation::Unset,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Operation::Set => "Set",
            Operation::Prepend => "Prepend",
            Operation::Append => "Append",
            Operation::Unset => "Unset",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Operation::Set => "Replace the variable with this exact value.",
            Operation::Prepend => {
                "Add colon-separated entries before the inherited value (for PATH-like variables)."
            }
            Operation::Append => {
                "Add colon-separated entries after the inherited value (for PATH-like variables)."
            }
            Operation::Unset => {
                "Remove the variable from new shells, even if a parent exported it."
            }
        }
    }

    pub const fn needs_value(self) -> bool {
        !matches!(self, Operation::Unset)
    }
}

fn default_operation() -> Operation {
    Operation::Set
}

fn default_scope() -> Scope {
    Scope::All
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scope {
    #[default]
    All,
    Shells {
        #[serde(default)]
        shells: BTreeSet<ShellId>,
    },
}

impl Scope {
    pub fn applies_to(&self, shell: ShellId) -> bool {
        match self {
            Scope::All => true,
            Scope::Shells { shells } => shells.contains(&shell),
        }
    }

    pub fn is_all(&self) -> bool {
        matches!(self, Scope::All)
    }

    pub fn shells(&self) -> Option<&BTreeSet<ShellId>> {
        match self {
            Scope::All => None,
            Scope::Shells { shells } => Some(shells),
        }
    }
}

/// A variable definition in the canonical library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default = "default_operation")]
    pub operation: Operation,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default = "default_scope")]
    pub scope: Scope,
}

impl Variable {
    pub fn new(name: impl Into<String>, operation: Operation, value: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            operation,
            value: value.into(),
            description: String::new(),
            enabled: true,
            secret: false,
            scope: Scope::All,
        }
    }
}

impl Default for Variable {
    fn default() -> Self {
        Self::new("", Operation::Set, "")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Shared,
    ShellSpecific,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedVar {
    pub variable_id: String,
    pub name: String,
    pub operation: Operation,
    pub value: String,
    pub secret: bool,
    pub origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShellConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub targets: Vec<PathBuf>,
}

/// The mutable, UI-facing environment document (the "working copy").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EnvironmentState {
    #[serde(default)]
    pub active_shell: Option<ShellId>,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub shells: BTreeMap<ShellId, ShellConfig>,
}

impl EnvironmentState {
    pub fn enabled_shells(&self) -> Vec<ShellId> {
        self.shells
            .iter()
            .filter(|(_, cfg)| cfg.enabled)
            .map(|(id, _)| *id)
            .collect()
    }

    pub fn is_enabled(&self, shell: ShellId) -> bool {
        self.shells.get(&shell).map(|c| c.enabled).unwrap_or(false)
    }

    pub fn targets(&self, shell: ShellId) -> &[PathBuf] {
        self.shells
            .get(&shell)
            .map(|c| c.targets.as_slice())
            .unwrap_or(&[])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AppliedInfo {
    #[serde(default)]
    pub transaction_id: String,
    #[serde(default)]
    pub applied_at: String,
    /// SHA-256 hex of each managed file after the last successful apply.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

/// On-disk state.toml shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedState {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub active_shell: Option<ShellId>,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub shells: BTreeMap<ShellId, ShellConfig>,
    #[serde(default)]
    pub applied: Option<AppliedInfo>,
}

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            revision: 0,
            active_shell: None,
            variables: Vec::new(),
            shells: BTreeMap::new(),
            applied: None,
        }
    }
}

impl PersistedState {
    pub fn environment(&self) -> EnvironmentState {
        EnvironmentState {
            active_shell: self.active_shell,
            variables: self.variables.clone(),
            shells: self.shells.clone(),
        }
    }
}

impl From<EnvironmentState> for PersistedState {
    fn from(value: EnvironmentState) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            revision: 0,
            active_shell: value.active_shell,
            variables: value.variables,
            shells: value.shells,
            applied: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];

    pub const fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub prompt_restart: bool,
    pub review_before_apply: bool,
    pub mask_secrets: bool,
    pub backup_retention: usize,
    pub confirm_delete: bool,
    pub active_view: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            prompt_restart: true,
            review_before_apply: true,
            mask_secrets: true,
            backup_retention: 20,
            confirm_delete: true,
            active_view: "workspace".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub variable_id: Option<String>,
    #[serde(default)]
    pub shell: Option<ShellId>,
    #[serde(default)]
    pub file: Option<PathBuf>,
    #[serde(default)]
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            variable_id: None,
            shell: None,
            file: None,
            hint: None,
        }
    }

    pub fn warning(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            code: code.into(),
            message: message.into(),
            variable_id: None,
            shell: None,
            file: None,
            hint: None,
        }
    }

    pub fn info(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Info,
            code: code.into(),
            message: message.into(),
            variable_id: None,
            shell: None,
            file: None,
            hint: None,
        }
    }

    pub fn with_variable(mut self, id: impl Into<String>) -> Self {
        self.variable_id = Some(id.into());
        self
    }

    pub fn with_shell(mut self, shell: ShellId) -> Self {
        self.shell = Some(shell);
        self
    }

    pub fn with_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.file = Some(file.into());
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

// ---------------------------------------------------------------------------
// Shell adapter support types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetContext {
    pub home: PathBuf,
    pub xdg_config_home: PathBuf,
    pub env: BTreeMap<String, String>,
}

impl TargetContext {
    pub fn new(home: PathBuf, xdg_config_home: PathBuf) -> Self {
        Self {
            home,
            xdg_config_home,
            env: BTreeMap::new(),
        }
    }

    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn env(&self, key: &str) -> Option<&str> {
        self.env.get(key).map(|s| s.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetCandidate {
    pub path: PathBuf,
    pub label: String,
    pub description: String,
    pub default: bool,
    pub login_only: bool,
}

impl TargetCandidate {
    pub fn new(
        path: impl Into<PathBuf>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: bool,
        login_only: bool,
    ) -> Self {
        Self {
            path: path.into(),
            label: label.into(),
            description: description.into(),
            default,
            login_only,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadHint {
    pub command: String,
    pub note: String,
}

impl ReloadHint {
    pub fn new(command: impl Into<String>, note: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            note: note.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectedKind {
    Literal,
    Dynamic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedAssignment {
    pub file: PathBuf,
    pub line: usize,
    pub raw: String,
    pub name: String,
    pub operation: Operation,
    /// Literal value for `DetectedKind::Literal`; `None` for dynamic expressions.
    pub value: Option<String>,
    pub kind: DetectedKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanResult {
    pub entries: Vec<DetectedAssignment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl ProbeCommand {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdapterError {
    #[error("{0}")]
    Message(String),
}

pub trait ShellAdapter: Send + Sync {
    fn id(&self) -> ShellId;
    fn display_name(&self) -> &'static str;

    /// Candidate binary names for launching a fresh session, in priority order.
    fn launch_binaries(&self) -> &'static [&'static str];

    /// Known startup files for this shell with the mode each one covers.
    fn known_targets(&self, ctx: &TargetContext) -> Vec<TargetCandidate>;

    /// Startup files that receive a loader when the shell is first set up.
    fn default_targets(&self, ctx: &TargetContext) -> Vec<PathBuf> {
        self.known_targets(ctx)
            .into_iter()
            .filter(|c| c.default)
            .map(|c| c.path)
            .collect()
    }

    /// Render the generated snippet. `vars` are already resolved and sorted.
    fn render_snippet(&self, vars: &[ResolvedVar], version: &str) -> Result<String, AdapterError>;

    /// Render the loader block that sources `generated_path`.
    fn render_loader(&self, generated_path: &Path) -> Result<String, AdapterError>;

    /// Scan a startup file for literal and dynamic variable assignments.
    fn scan(&self, file: &ScannedFile) -> ScanResult;

    /// Extra adapter-specific validation for one variable.
    fn validate(&self, _var: &Variable) -> Vec<Diagnostic> {
        Vec::new()
    }

    /// Fixed, target-aware argv for a fresh interactive session.
    fn fresh_session_args(&self, targets: &[PathBuf]) -> Vec<OsString>;

    /// Copyable reload hint for an existing session.
    fn reload_hint(&self, target: &Path) -> ReloadHint;

    /// Command that sources a candidate generated file in a clean shell and prints env as NUL bytes.
    fn probe_command(&self, generated_path: &Path) -> ProbeCommand;
}

// ---------------------------------------------------------------------------
// Plan / apply types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Generated,
    Startup,
    State,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFingerprint {
    pub path: PathBuf,
    pub existed: bool,
    pub sha256: String,
}

impl FileFingerprint {
    pub fn absent(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            existed: false,
            sha256: "absent".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFile {
    pub path: PathBuf,
    pub kind: FileKind,
    pub shell: Option<ShellId>,
    pub before: Option<String>,
    /// `None` means delete the file.
    pub after: Option<String>,
    pub diff: String,
}

impl PlannedFile {
    pub fn is_delete(&self) -> bool {
        self.after.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlanSummary {
    pub added_variables: usize,
    pub updated_variables: usize,
    pub removed_variables: usize,
    pub files_changed: usize,
    pub files_created: usize,
    pub files_deleted: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyPlan {
    pub id: String,
    pub base_revision: u64,
    pub new_revision: u64,
    pub state_fingerprint: FileFingerprint,
    pub fingerprints: Vec<FileFingerprint>,
    pub files: Vec<PlannedFile>,
    pub new_state_toml: String,
    pub summary: PlanSummary,
    pub diagnostics: Vec<Diagnostic>,
    pub changed_shells: Vec<ShellId>,
    /// True when the variable library or shell/target configuration differs from the
    /// last applied state (even if no startup file content changes).
    pub state_changed: bool,
}

impl ApplyPlan {
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn can_apply(&self) -> bool {
        !self.has_errors() && (!self.files.is_empty() || self.state_changed)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.is_error())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReceipt {
    pub transaction_id: String,
    pub state: EnvironmentState,
    pub applied: AppliedInfo,
    pub changed_shells: Vec<ShellId>,
    pub files_written: Vec<PathBuf>,
    pub backup_dir: Option<PathBuf>,
}

// ---------------------------------------------------------------------------
// Restart flow types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingRestart {
    pub shell: ShellId,
    #[serde(default)]
    pub transaction_id: String,
    #[serde(default)]
    pub since: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub shell: ShellId,
    pub shell_binary: PathBuf,
    pub shell_args: Vec<OsString>,
    pub terminal_program: PathBuf,
    pub terminal_args: Vec<OsString>,
    /// Human-readable command preview, e.g. `/usr/bin/bash -l`.
    pub display_command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchReceipt {
    pub shell: ShellId,
    pub display_command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LauncherStatus {
    pub xdg_terminal_exec: Option<PathBuf>,
    pub terminals: Vec<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RestartError {
    #[error("{shell} is not installed")]
    ShellNotInstalled { shell: ShellId },
    #[error("no terminal emulator was found")]
    NoTerminal,
    #[error("could not launch {program}: {message}")]
    LaunchFailed { program: PathBuf, message: String },
    #[error("{program} exited with an error")]
    TerminalFailed {
        program: PathBuf,
        code: Option<i32>,
        stderr: String,
    },
    #[error("invalid launch plan: {0}")]
    InvalidPlan(String),
}

pub trait ShellRestarter: Send + Sync {
    fn launcher_status(&self) -> LauncherStatus;
    fn plan_launch(&self, shell: ShellId, targets: &[PathBuf]) -> Result<LaunchPlan, RestartError>;
    fn launch(&self, plan: &LaunchPlan) -> Result<LaunchReceipt, RestartError>;
}

/// Returns the current UTC time as RFC 3339, falling back to Unix seconds.
pub fn now_rfc3339() -> String {
    use time::format_description::well_known::Rfc3339;
    match time::OffsetDateTime::now_utc().format(&Rfc3339) {
        Ok(s) => s,
        Err(_) => format!("{}Z", time::OffsetDateTime::now_utc().unix_timestamp()),
    }
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn display_path(path: &Path) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let home = Path::new(&home);
        if let Ok(stripped) = path.strip_prefix(home) {
            if stripped.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", stripped.display());
        }
    }
    path.display().to_string()
}
