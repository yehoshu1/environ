//! UI-only state types for the Environ GPUI application.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use environ_core::{ApplyPlan, Operation, PlanSummary, ShellId};
use environ_services::ImportReport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MainView {
    Workspace,
    History,
    Settings,
    About,
}

impl MainView {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            MainView::Workspace => "Environment",
            MainView::History => "History & backups",
            MainView::Settings => "Settings",
            MainView::About => "About",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    All,
    ThisShell,
    Shared,
    Secrets,
    Disabled,
}

impl Filter {
    pub(crate) const ALL: [Filter; 5] = [
        Filter::All,
        Filter::ThisShell,
        Filter::Shared,
        Filter::Secrets,
        Filter::Disabled,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::ThisShell => "This shell",
            Filter::Shared => "Shared",
            Filter::Secrets => "Secrets",
            Filter::Disabled => "Disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlashKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct Flash {
    pub(crate) kind: FlashKind,
    pub(crate) text: String,
}

impl Flash {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            kind: FlashKind::Info,
            text: text.into(),
        }
    }
    pub(crate) fn success(text: impl Into<String>) -> Self {
        Self {
            kind: FlashKind::Success,
            text: text.into(),
        }
    }
    pub(crate) fn warning(text: impl Into<String>) -> Self {
        Self {
            kind: FlashKind::Warning,
            text: text.into(),
        }
    }
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            kind: FlashKind::Error,
            text: text.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditorMode {
    New,
    Edit(String),
}

#[derive(Debug, Clone)]
pub(crate) struct EditorState {
    pub(crate) mode: EditorMode,
    pub(crate) operation: Operation,
    pub(crate) scope_all: bool,
    pub(crate) scope_shells: BTreeSet<ShellId>,
    pub(crate) secret: bool,
    pub(crate) enabled: bool,
    pub(crate) error: Option<String>,
    pub(crate) is_override: bool,
    pub(crate) from_shell: Option<ShellId>,
}

impl EditorState {
    pub(crate) fn new(from_shell: Option<ShellId>) -> Self {
        Self {
            mode: EditorMode::New,
            operation: Operation::Set,
            scope_all: true,
            scope_shells: BTreeSet::new(),
            secret: false,
            enabled: true,
            error: None,
            is_override: false,
            from_shell,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct PreviewState {
    pub(crate) plan: ApplyPlan,
    pub(crate) reveal_secrets: bool,
    pub(crate) error: Option<String>,
    pub(crate) conflict_files: Vec<PathBuf>,
    pub(crate) applying: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum RestartOutcome {
    Success(String),
    Failure { message: String, hint: String },
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RestartPromptState {
    /// Shells offered in this prompt (changed installed shells, or pending shells).
    pub(crate) shells: Vec<ShellId>,
    pub(crate) selected: BTreeSet<ShellId>,
    pub(crate) transaction_id: String,
    /// Changed shells that are not installed; shown as muted notes only.
    pub(crate) uninstalled: Vec<ShellId>,
    /// True when opened immediately after an apply (enables the Restart later semantics).
    pub(crate) from_apply: bool,
    /// True once Restart now has been attempted at least once.
    pub(crate) attempted: bool,
    pub(crate) results: BTreeMap<ShellId, RestartOutcome>,
}

#[derive(Debug, Clone)]
pub(crate) struct ImportState {
    pub(crate) report: ImportReport,
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) warning: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlay {
    None,
    Editor,
    Preview,
    Restart,
    Import,
    Targets,
    ConfirmDelete,
    AddShell,
}

pub(crate) fn summary_text(summary: &PlanSummary, changed_shells: &[ShellId]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if summary.added_variables > 0 {
        parts.push(format!("{} added", summary.added_variables));
    }
    if summary.updated_variables > 0 {
        parts.push(format!("{} updated", summary.updated_variables));
    }
    if summary.removed_variables > 0 {
        parts.push(format!("{} removed", summary.removed_variables));
    }
    if parts.is_empty() {
        parts.push("No variable changes".to_string());
    }
    let shells = if changed_shells.is_empty() {
        "no shell restart needed".to_string()
    } else {
        format!(
            "restart: {}",
            changed_shells
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    format!(
        "{} → {} file(s) → {}",
        parts.join(", "),
        summary.files_changed,
        shells
    )
}

pub(crate) fn file_kind_label(kind: environ_core::FileKind) -> &'static str {
    match kind {
        environ_core::FileKind::Generated => "generated",
        environ_core::FileKind::Startup => "startup file",
        environ_core::FileKind::State => "state",
    }
}

/// Heuristic used when importing existing variables that look like credentials.
pub(crate) fn looks_secret(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "AUTH",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}
