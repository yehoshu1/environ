//! Retained application state and actions. Rendering lives in `view.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use environ_core::{
    APP_VERSION, AppSettings, AppliedInfo, Diagnostic, EnvironmentState, LauncherStatus, Operation,
    Origin, PendingRestart, PlanSummary, ResolvedVar, RestartError, Scope, Severity, ShellConfig,
    ShellId, ThemeMode as ThemePreference, Variable, is_valid_name, new_id, resolve_for_shell,
    validate_variable,
};
use environ_services::{
    ApplyError, Bootstrap, ShellDetection, TransactionSummary, WorkspaceService,
};
use environ_shells::{adapter, all_adapters};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};

use crate::state::{
    EditorMode, EditorState, Filter, Flash, ImportState, MainView, Overlay, PreviewState,
    RestartOutcome, RestartPromptState, looks_secret, summary_text,
};

pub struct EnvironApp {
    pub(crate) service: WorkspaceService,
    pub(crate) fatal: Option<String>,
    pub(crate) working: EnvironmentState,
    pub(crate) baseline: EnvironmentState,
    pub(crate) revision: u64,
    pub(crate) applied: Option<AppliedInfo>,
    pub(crate) settings: AppSettings,
    pub(crate) detection: Vec<ShellDetection>,
    pub(crate) default_shell: Option<ShellId>,
    pub(crate) pending_restarts: Vec<PendingRestart>,
    pub(crate) drift: Vec<PathBuf>,
    pub(crate) warnings: Vec<String>,
    pub(crate) launcher_status: LauncherStatus,
    pub(crate) view: MainView,
    pub(crate) filter: Filter,
    pub(crate) search_query: String,
    pub(crate) flash: Option<Flash>,
    pub(crate) overlay: Overlay,
    pub(crate) editor: Option<EditorState>,
    pub(crate) preview: Option<PreviewState>,
    pub(crate) restart: Option<RestartPromptState>,
    pub(crate) import: Option<ImportState>,
    pub(crate) import_shell: Option<ShellId>,
    pub(crate) targets_shell: Option<ShellId>,
    pub(crate) delete_id: Option<String>,
    pub(crate) history: Vec<TransactionSummary>,
    pub(crate) search_input: Entity<InputState>,
    pub(crate) editor_name: Entity<InputState>,
    pub(crate) editor_value: Entity<InputState>,
    pub(crate) editor_description: Entity<InputState>,
    pub(crate) target_custom_input: Entity<InputState>,
    pub(crate) _subscriptions: Vec<Subscription>,
}

impl EnvironApp {
    pub fn new(service: WorkspaceService, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search variables…"));
        let editor_name = cx.new(|cx| InputState::new(window, cx).placeholder("VARIABLE_NAME"));
        let editor_value = cx.new(|cx| InputState::new(window, cx).placeholder("Value"));
        let editor_description =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional description"));
        let target_custom_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("/absolute/path/to/startup-file"));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &search_input,
            window,
            |this: &mut Self, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_query = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &editor_name,
            window,
            |_this: &mut Self, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &editor_value,
            window,
            |_this: &mut Self, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &editor_description,
            window,
            |_this: &mut Self, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));

        let mut app = Self {
            service,
            fatal: None,
            working: EnvironmentState::default(),
            baseline: EnvironmentState::default(),
            revision: 0,
            applied: None,
            settings: AppSettings::default(),
            detection: Vec::new(),
            default_shell: None,
            pending_restarts: Vec::new(),
            drift: Vec::new(),
            warnings: Vec::new(),
            launcher_status: LauncherStatus::default(),
            view: MainView::Workspace,
            filter: Filter::All,
            search_query: String::new(),
            flash: None,
            overlay: Overlay::None,
            editor: None,
            preview: None,
            restart: None,
            import: None,
            import_shell: None,
            targets_shell: None,
            delete_id: None,
            history: Vec::new(),
            search_input,
            editor_name,
            editor_value,
            editor_description,
            target_custom_input,
            _subscriptions: subscriptions,
        };

        match app.service.bootstrap() {
            Ok(boot) => {
                app.adopt_bootstrap(boot, true);
                app.apply_theme(window, cx);
            }
            Err(e) => {
                app.fatal = Some(format!("Environ could not load your configuration: {e}"));
            }
        }
        app
    }

    pub(crate) fn retry_bootstrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.service.bootstrap() {
            Ok(boot) => {
                self.fatal = None;
                self.adopt_bootstrap(boot, true);
                self.apply_theme(window, cx);
                self.flash = Some(Flash::info("Loaded configuration."));
            }
            Err(e) => {
                self.fatal = Some(format!("Environ could not load your configuration: {e}"));
            }
        }
        cx.notify();
    }

    /// Adopts a bootstrap snapshot. When `replace_working` is true the working copy is reset
    /// to the applied baseline; otherwise only metadata is refreshed.
    fn adopt_bootstrap(&mut self, boot: Bootstrap, replace_working: bool) {
        self.baseline = boot.baseline.clone();
        if replace_working {
            self.working = boot.working.clone();
        }
        self.revision = boot.revision;
        self.applied = boot.applied.clone();
        self.settings = boot.settings.clone();
        self.detection = boot.detection.clone();
        self.default_shell = boot.default_shell;
        self.pending_restarts = boot.pending_restarts.clone();
        self.drift = boot.drift.clone();
        self.warnings = boot.warnings.clone();
        self.launcher_status = boot.launcher_status.clone();

        if replace_working {
            self.overlay = Overlay::None;
            self.editor = None;
            self.preview = None;
            self.restart = None;
            self.import = None;
            self.import_shell = None;
            self.targets_shell = None;
            self.delete_id = None;
            self.view = MainView::Workspace;
            self.filter = Filter::All;
            self.search_query.clear();
        }
        self.ensure_active_shell();

        if !self.warnings.is_empty() && self.flash.is_none() {
            self.flash = Some(Flash::warning(self.warnings.join(" ")));
        }
    }

    pub(crate) fn apply_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::{Theme as KitTheme, ThemeMode as KitThemeMode};
        match self.settings.theme {
            ThemePreference::System => KitTheme::sync_system_appearance(Some(window), cx),
            ThemePreference::Light => KitTheme::change(KitThemeMode::Light, Some(window), cx),
            ThemePreference::Dark => KitTheme::change(KitThemeMode::Dark, Some(window), cx),
        }
    }

    // ------------------------------------------------------------------
    // Basic derived state
    // ------------------------------------------------------------------

    pub(crate) fn active_shell(&self) -> Option<ShellId> {
        if let Some(shell) = self.working.active_shell
            && self.working.is_enabled(shell)
        {
            return Some(shell);
        }
        self.working.enabled_shells().first().copied()
    }

    pub(crate) fn ensure_active_shell(&mut self) {
        let active_ok = self
            .working
            .active_shell
            .map(|s| self.working.is_enabled(s))
            .unwrap_or(false);
        if !active_ok {
            self.working.active_shell = self.working.enabled_shells().first().copied();
        }
    }

    pub(crate) fn set_active_shell(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        if self.working.is_enabled(shell) {
            self.working.active_shell = Some(shell);
            self.view = MainView::Workspace;
            self.overlay = Overlay::None;
            self.flash = None;
            cx.notify();
        }
    }

    pub(crate) fn is_installed(&self, shell: ShellId) -> bool {
        self.detection
            .iter()
            .find(|d| d.shell == shell)
            .map(|d| d.installed)
            .unwrap_or(false)
    }

    pub(crate) fn pending_restart_for(&self, shell: ShellId) -> bool {
        self.pending_restarts.iter().any(|p| p.shell == shell)
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.working.variables != self.baseline.variables
            || self.working.shells != self.baseline.shells
    }

    pub(crate) fn has_applyable_work(&self) -> bool {
        self.is_dirty() || !self.drift.is_empty()
    }

    /// Number of pending logical changes shown on the Review & apply button.
    pub(crate) fn pending_count(&self) -> usize {
        let base_ids: BTreeSet<&str> = self
            .baseline
            .variables
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        let work_ids: BTreeSet<&str> = self
            .working
            .variables
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        let mut count = work_ids.symmetric_difference(&base_ids).count();
        for var in &self.working.variables {
            if let Some(old) = self.baseline.variables.iter().find(|v| v.id == var.id)
                && old != var
            {
                count += 1;
            }
        }
        for shell in ShellId::ALL {
            let old = self.baseline.shells.get(&shell);
            let new = self.working.shells.get(&shell);
            if old != new {
                count += 1;
            }
        }
        count.max(if self.is_dirty() { 1 } else { 0 })
    }

    pub(crate) fn variables_for_active_shell(&self) -> Vec<&Variable> {
        let Some(shell) = self.active_shell() else {
            return Vec::new();
        };
        let mut rows: Vec<&Variable> = self
            .working
            .variables
            .iter()
            .filter(|v| v.scope.applies_to(shell))
            .collect();
        rows.sort_by(|a, b| {
            let origin = |v: &Variable| if v.scope.is_all() { 1 } else { 0 };
            a.name
                .cmp(&b.name)
                .then(origin(a).cmp(&origin(b)))
                .then(a.id.cmp(&b.id))
        });
        rows
    }

    pub(crate) fn shell_has_override_for(&self, name: &str, shell: ShellId) -> bool {
        self.working.variables.iter().any(|v| {
            v.name == name
                && matches!(&v.scope, Scope::Shells { shells } if shells.contains(&shell))
        })
    }

    pub(crate) fn targets_for(&self, shell: ShellId) -> Vec<PathBuf> {
        self.working.targets(shell).to_vec()
    }

    pub(crate) fn reload_command_for(&self, shell: ShellId) -> String {
        let targets = self.working.targets(shell);
        let Some(target) = targets.first() else {
            return "Open a new terminal window.".to_string();
        };
        let hint = adapter(shell).reload_hint(target);
        format!("{} — {}", hint.command, hint.note)
    }

    fn set_flash(&mut self, flash: Flash) {
        self.flash = Some(flash);
    }

    // ------------------------------------------------------------------
    // Shells and startup targets
    // ------------------------------------------------------------------

    pub(crate) fn default_targets_for(&self, shell: ShellId) -> Vec<PathBuf> {
        let detected: Vec<PathBuf> = self
            .detection
            .iter()
            .find(|d| d.shell == shell)
            .map(|d| {
                d.targets
                    .iter()
                    .filter(|t| t.default)
                    .map(|t| t.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        if detected.is_empty() {
            self.service.default_targets_for(shell)
        } else {
            detected
        }
    }

    pub(crate) fn add_shell(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        let defaults = self.default_targets_for(shell);
        let cfg = self
            .working
            .shells
            .entry(shell)
            .or_insert_with(|| ShellConfig {
                enabled: true,
                targets: defaults.clone(),
            });
        cfg.enabled = true;
        if cfg.targets.is_empty() {
            cfg.targets = defaults;
        }
        self.working.active_shell = Some(shell);
        self.view = MainView::Workspace;
        self.overlay = Overlay::None;
        self.set_flash(Flash::info(format!(
            "{} added to the draft with {} startup target(s). Review & apply to write files.",
            shell.display_name(),
            self.working.targets(shell).len()
        )));
        cx.notify();
    }

    pub(crate) fn open_add_shell(&mut self, cx: &mut Context<Self>) {
        self.overlay = Overlay::AddShell;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn open_targets(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        self.targets_shell = Some(shell);
        self.overlay = Overlay::Targets;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn close_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = Overlay::None;
        self.targets_shell = None;
        self.editor = None;
        self.preview = None;
        self.restart = None;
        self.import = None;
        self.import_shell = None;
        self.delete_id = None;
        cx.notify();
    }

    pub(crate) fn toggle_target(
        &mut self,
        shell: ShellId,
        path: PathBuf,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cfg) = self.working.shells.get_mut(&shell) else {
            return;
        };
        if checked {
            if !cfg.targets.contains(&path) {
                cfg.targets.push(path);
            }
        } else {
            cfg.targets.retain(|p| p != &path);
        }
        cx.notify();
    }

    pub(crate) fn add_custom_target(
        &mut self,
        shell: ShellId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.target_custom_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.set_flash(Flash::warning("Enter an absolute path to a startup file."));
            cx.notify();
            return;
        }
        let path = PathBuf::from(&raw);
        if !path.is_absolute() {
            self.set_flash(Flash::warning(
                "Startup file paths must be absolute (for example /home/you/.bashrc).",
            ));
            cx.notify();
            return;
        }
        let Some(cfg) = self.working.shells.get_mut(&shell) else {
            return;
        };
        if !cfg.targets.contains(&path) {
            cfg.targets.push(path);
        }
        self.target_custom_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn disable_shell(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        if let Some(cfg) = self.working.shells.get_mut(&shell) {
            cfg.enabled = false;
        }
        self.ensure_active_shell();
        self.overlay = Overlay::None;
        self.targets_shell = None;
        self.set_flash(Flash::info(format!(
            "{} will be removed from the draft when you apply. Its startup loader will be removed and its generated file deleted.",
            shell.display_name()
        )));
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Editor
    // ------------------------------------------------------------------

    fn set_editor_inputs(
        &mut self,
        name: &str,
        value: &str,
        description: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_name
            .update(cx, |state, cx| state.set_value(name, window, cx));
        self.editor_value
            .update(cx, |state, cx| state.set_value(value, window, cx));
        self.editor_description
            .update(cx, |state, cx| state.set_value(description, window, cx));
    }

    pub(crate) fn open_editor_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from_shell = self.active_shell();
        self.editor = Some(EditorState::new(from_shell));
        self.set_editor_inputs("", "", "", window, cx);
        self.overlay = Overlay::Editor;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn open_editor_edit(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(var) = self.working.variables.iter().find(|v| v.id == id).cloned() else {
            return;
        };
        let scope_shells = match &var.scope {
            Scope::All => BTreeSet::new(),
            Scope::Shells { shells } => shells.clone(),
        };
        self.editor = Some(EditorState {
            mode: EditorMode::Edit(var.id.clone()),
            operation: var.operation,
            scope_all: var.scope.is_all(),
            scope_shells,
            secret: var.secret,
            enabled: var.enabled,
            error: None,
            is_override: matches!(var.scope, Scope::Shells { .. }),
            from_shell: None,
        });
        self.set_editor_inputs(&var.name, &var.value, &var.description, window, cx);
        self.overlay = Overlay::Editor;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn open_editor_override(
        &mut self,
        id: &str,
        shell: ShellId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(var) = self.working.variables.iter().find(|v| v.id == id).cloned() else {
            return;
        };
        let effective = resolve_for_shell(&self.working, shell)
            .into_iter()
            .find(|v| v.name == var.name)
            .map(|v| v.value)
            .unwrap_or_else(|| var.value.clone());
        self.editor = Some(EditorState {
            mode: EditorMode::New,
            operation: if var.operation == Operation::Unset {
                Operation::Unset
            } else {
                var.operation
            },
            scope_all: false,
            scope_shells: BTreeSet::from([shell]),
            secret: var.secret,
            enabled: true,
            error: None,
            is_override: true,
            from_shell: Some(shell),
        });
        let value = if var.operation == Operation::Unset {
            ""
        } else {
            &effective
        };
        self.set_editor_inputs(&var.name, value, &var.description, window, cx);
        self.overlay = Overlay::Editor;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn editor_draft(&self, cx: &gpui_kit::App) -> Variable {
        let ed = self
            .editor
            .clone()
            .unwrap_or_else(|| EditorState::new(None));
        let id = match &ed.mode {
            EditorMode::New => new_id(),
            EditorMode::Edit(id) => id.clone(),
        };
        let name = self.editor_name.read(cx).value().trim().to_string();
        let value = self.editor_value.read(cx).value().to_string();
        let description = self.editor_description.read(cx).value().trim().to_string();
        let scope = if ed.scope_all {
            Scope::All
        } else {
            Scope::Shells {
                shells: ed.scope_shells.clone(),
            }
        };
        Variable {
            id,
            name,
            operation: ed.operation,
            value: if ed.operation == Operation::Unset {
                String::new()
            } else {
                value
            },
            description,
            enabled: ed.enabled,
            secret: ed.secret,
            scope,
        }
    }

    pub(crate) fn editor_diagnostics(&self, cx: &gpui_kit::App) -> Vec<Diagnostic> {
        let draft = self.editor_draft(cx);
        let others: Vec<Variable> = self
            .working
            .variables
            .iter()
            .filter(|v| v.id != draft.id)
            .cloned()
            .collect();
        let mut diags = validate_variable(&draft, &others);
        for a in all_adapters() {
            diags.extend(a.validate(&draft));
        }
        diags.sort_by_key(|d| match d.severity {
            Severity::Error => 0u8,
            Severity::Warning => 1,
            Severity::Info => 2,
        });
        diags
    }

    pub(crate) fn editor_preview_lines(&self, cx: &gpui_kit::App) -> Vec<(ShellId, Vec<String>)> {
        let draft = self.editor_draft(cx);
        if !is_valid_name(&draft.name) {
            return Vec::new();
        }
        let mut shells: Vec<ShellId> = if draft.scope.is_all() {
            self.working.enabled_shells()
        } else {
            self.working
                .enabled_shells()
                .into_iter()
                .filter(|s| draft.scope.applies_to(*s))
                .collect()
        };
        if shells.is_empty() {
            shells = match &draft.scope {
                Scope::All => ShellId::ALL.to_vec(),
                Scope::Shells { shells } => shells.iter().copied().collect(),
            };
        }
        let origin = if draft.scope.is_all() {
            Origin::Shared
        } else {
            Origin::ShellSpecific
        };
        let resolved = ResolvedVar {
            variable_id: draft.id.clone(),
            name: draft.name.clone(),
            operation: draft.operation,
            value: draft.value.clone(),
            secret: draft.secret,
            origin,
        };
        let mut out = Vec::new();
        for shell in shells {
            if let Ok(snippet) =
                adapter(shell).render_snippet(std::slice::from_ref(&resolved), APP_VERSION)
            {
                let lines: Vec<String> = snippet
                    .lines()
                    .skip(3)
                    .filter(|l| !l.trim().is_empty())
                    .map(String::from)
                    .collect();
                out.push((shell, lines));
            }
        }
        out
    }

    pub(crate) fn save_editor(&mut self, cx: &mut Context<Self>) {
        let draft = self.editor_draft(cx);
        let diagnostics = self.editor_diagnostics(cx);
        if let Some(err) = diagnostics.iter().find(|d| d.severity == Severity::Error) {
            if let Some(ed) = self.editor.as_mut() {
                ed.error = Some(err.message.clone());
            }
            cx.notify();
            return;
        }
        let is_edit = matches!(
            self.editor.as_ref().map(|e| &e.mode),
            Some(EditorMode::Edit(_))
        );
        if is_edit {
            if let Some(existing) = self.working.variables.iter_mut().find(|v| v.id == draft.id) {
                *existing = draft;
            } else {
                self.working.variables.push(draft);
            }
        } else {
            self.working.variables.push(draft);
        }
        self.overlay = Overlay::None;
        self.editor = None;
        self.set_flash(Flash::info(
            "Saved to draft. Review & apply to write files.",
        ));
        cx.notify();
    }

    pub(crate) fn set_editor_operation(&mut self, op: Operation, cx: &mut Context<Self>) {
        if let Some(ed) = self.editor.as_mut() {
            ed.operation = op;
            ed.error = None;
        }
        cx.notify();
    }

    pub(crate) fn set_editor_scope_all(&mut self, all: bool, cx: &mut Context<Self>) {
        let active = self.active_shell();
        if let Some(ed) = self.editor.as_mut() {
            ed.scope_all = all;
            if !all
                && ed.scope_shells.is_empty()
                && let Some(shell) = active
            {
                ed.scope_shells.insert(shell);
            }
            ed.error = None;
        }
        cx.notify();
    }

    pub(crate) fn toggle_editor_scope_shell(
        &mut self,
        shell: ShellId,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self.editor.as_mut() {
            if checked {
                ed.scope_shells.insert(shell);
            } else {
                ed.scope_shells.remove(&shell);
            }
            ed.error = None;
        }
        cx.notify();
    }

    pub(crate) fn set_editor_flag(
        &mut self,
        which: &'static str,
        value: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self.editor.as_mut() {
            match which {
                "secret" => ed.secret = value,
                "enabled" => ed.enabled = value,
                _ => {}
            }
        }
        cx.notify();
    }

    pub(crate) fn fill_editor_name(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_name
            .update(cx, |state, cx| state.set_value(name, window, cx));
        if let Some(ed) = self.editor.as_mut() {
            ed.error = None;
        }
        cx.notify();
    }

    pub(crate) fn request_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.settings.confirm_delete {
            self.delete_id = Some(id.to_string());
            self.overlay = Overlay::ConfirmDelete;
        } else {
            self.remove_variable(id);
            self.overlay = Overlay::None;
            self.editor = None;
            self.set_flash(Flash::info(
                "Variable removed from draft. Review & apply to update your shells.",
            ));
        }
        cx.notify();
    }

    pub(crate) fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.delete_id = None;
        self.overlay = if self.editor.is_some() {
            Overlay::Editor
        } else {
            Overlay::None
        };
        cx.notify();
    }

    pub(crate) fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.delete_id.take() {
            self.remove_variable(&id);
        }
        self.overlay = Overlay::None;
        self.editor = None;
        self.set_flash(Flash::info(
            "Variable removed from draft. Review & apply to update your shells.",
        ));
        cx.notify();
    }

    fn remove_variable(&mut self, id: &str) {
        self.working.variables.retain(|v| v.id != id);
    }

    pub(crate) fn toggle_variable_enabled(
        &mut self,
        id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(var) = self.working.variables.iter_mut().find(|v| v.id == id) {
            var.enabled = enabled;
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Preview / apply / conflict recovery
    // ------------------------------------------------------------------

    pub(crate) fn open_preview(&mut self, cx: &mut Context<Self>) {
        if self.fatal.is_some() {
            return;
        }
        match self.service.build_plan(&self.working) {
            Ok(plan) => {
                if plan.files.is_empty()
                    && !plan.state_changed
                    && plan.diagnostics.is_empty()
                    && self.drift.is_empty()
                {
                    self.set_flash(Flash::info(
                        "No changes to apply. Edit a variable or a startup target first.",
                    ));
                    cx.notify();
                    return;
                }
                self.preview = Some(PreviewState {
                    plan,
                    reveal_secrets: false,
                    error: None,
                    conflict_files: Vec::new(),
                    applying: false,
                });
                self.overlay = Overlay::Preview;
                self.flash = None;
            }
            Err(e) => {
                self.set_flash(Flash::error(format!("Could not build a preview: {e}")));
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_reveal_secrets(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.preview.as_mut() {
            p.reveal_secrets = !p.reveal_secrets;
        }
        cx.notify();
    }

    pub(crate) fn apply_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        if preview.applying || !preview.plan.can_apply() {
            return;
        }
        let plan = preview.plan.clone();
        if let Some(p) = self.preview.as_mut() {
            p.applying = true;
            p.error = None;
            p.conflict_files.clear();
        }
        cx.notify();

        match self.service.apply(&plan) {
            Ok(receipt) => {
                let txn_id = receipt.transaction_id.clone();
                let changed = receipt.changed_shells.clone();
                let summary = plan.summary.clone();
                // Refresh everything from disk so baseline, history and drift are exact.
                let boot = match self.service.bootstrap() {
                    Ok(b) => b,
                    Err(e) => {
                        if let Some(p) = self.preview.as_mut() {
                            p.applying = false;
                            p.error = Some(format!("Applied, but reloading state failed: {e}"));
                        }
                        cx.notify();
                        return;
                    }
                };
                self.adopt_bootstrap(boot, true);

                let installed_restartable: Vec<ShellId> = changed
                    .iter()
                    .copied()
                    .filter(|s| self.is_installed(*s))
                    .collect();
                let uninstalled: Vec<ShellId> = changed
                    .iter()
                    .copied()
                    .filter(|s| !self.is_installed(*s))
                    .collect();

                // Pending flags are persisted right away for every changed installed shell.
                // Restart now clears each shell that launches successfully; Restart later
                // simply closes the prompt and leaves the flags in place.
                if !installed_restartable.is_empty() {
                    if let Err(e) = self
                        .service
                        .mark_restart_later(&installed_restartable, &txn_id)
                    {
                        self.warnings
                            .push(format!("Could not save restart reminder: {e}"));
                    }
                    self.pending_restarts = self.service.pending_restarts();
                }

                let file_count = summary.files_changed;
                let variable_text = summary_text(&summary, &[]);
                let _ = variable_text;

                if !installed_restartable.is_empty() && self.settings.prompt_restart {
                    self.restart = Some(RestartPromptState {
                        shells: installed_restartable.clone(),
                        selected: installed_restartable.iter().copied().collect(),
                        transaction_id: txn_id.clone(),
                        uninstalled: uninstalled.clone(),
                        from_apply: true,
                        attempted: false,
                        results: BTreeMap::new(),
                    });
                    self.overlay = Overlay::Restart;
                } else {
                    self.overlay = Overlay::None;
                    let mut msg = format!("Applied {file_count} file(s).");
                    if !installed_restartable.is_empty() {
                        let names = installed_restartable
                            .iter()
                            .map(|s| s.display_name())
                            .collect::<Vec<_>>()
                            .join(", ");
                        msg.push_str(&format!(" Restart pending for {names} — use Restart pending in the header when ready."));
                    }
                    if !uninstalled.is_empty() {
                        let names = uninstalled
                            .iter()
                            .map(|s| s.display_name())
                            .collect::<Vec<_>>()
                            .join(", ");
                        msg.push_str(&format!(
                            " {names} not installed; open a new session after installing."
                        ));
                    }
                    if changed.is_empty() {
                        msg = format!("Applied. {file_count} file(s) updated.");
                    }
                    self.set_flash(Flash::success(msg.clone()));
                    push_toast(window, cx, ToastKind::Success, "Changes applied", &msg);
                }
            }
            Err(ApplyError::Conflict { files }) => {
                if let Some(p) = self.preview.as_mut() {
                    p.applying = false;
                    p.conflict_files = files.clone();
                    p.error = Some(format!(
                        "These files changed on disk since the preview was built: {}",
                        files
                            .iter()
                            .map(|f| f.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
            Err(e) => {
                if let Some(p) = self.preview.as_mut() {
                    p.applying = false;
                    p.error = Some(e.to_string());
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn reload_preview_after_conflict(&mut self, cx: &mut Context<Self>) {
        let working = self.working.clone();
        match self.service.refresh_preserving_working(&working) {
            Ok(boot) => {
                self.adopt_bootstrap(boot, false);
                match self.service.build_plan(&self.working) {
                    Ok(plan) => {
                        if let Some(p) = self.preview.as_mut() {
                            p.plan = plan;
                            p.error = None;
                            p.conflict_files.clear();
                            p.applying = false;
                        }
                        self.set_flash(Flash::info(
                            "Reloaded files from disk and rebuilt the preview.",
                        ));
                    }
                    Err(e) => {
                        if let Some(p) = self.preview.as_mut() {
                            p.error = Some(format!("Could not rebuild the preview: {e}"));
                        }
                    }
                }
            }
            Err(e) => {
                if let Some(p) = self.preview.as_mut() {
                    p.error = Some(format!("Could not reload state: {e}"));
                }
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Restart prompt
    // ------------------------------------------------------------------

    pub(crate) fn open_restart_from_pending(&mut self, cx: &mut Context<Self>) {
        let shells: Vec<ShellId> = self.pending_restarts.iter().map(|p| p.shell).collect();
        if shells.is_empty() {
            self.set_flash(Flash::info("No shells are waiting for a restart."));
            cx.notify();
            return;
        }
        self.restart = Some(RestartPromptState {
            selected: shells.iter().copied().collect(),
            shells,
            transaction_id: String::new(),
            uninstalled: Vec::new(),
            from_apply: false,
            attempted: false,
            results: BTreeMap::new(),
        });
        self.overlay = Overlay::Restart;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn toggle_restart_shell(
        &mut self,
        shell: ShellId,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = self.restart.as_mut() {
            if checked {
                r.selected.insert(shell);
            } else {
                r.selected.remove(&shell);
            }
        }
        cx.notify();
    }

    pub(crate) fn restart_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.restart.clone() else {
            return;
        };
        let selected: Vec<ShellId> = state
            .shells
            .iter()
            .copied()
            .filter(|s| state.selected.contains(s))
            .collect();
        if selected.is_empty() {
            self.set_flash(Flash::warning(
                "Select at least one shell to restart, or close the prompt.",
            ));
            cx.notify();
            return;
        }

        // Ensure every offered shell is marked pending first. Successful launches then clear
        // their own flag; unchecked shells and failures remain pending for later.
        if !state.from_apply || state.transaction_id.is_empty() {
            // Pending-mode: flags already exist; nothing to re-stamp.
        } else if let Err(e) = self
            .service
            .mark_restart_later(&state.shells, &state.transaction_id)
        {
            self.warnings
                .push(format!("Could not update pending restarts: {e}"));
        }

        let mut results: BTreeMap<ShellId, RestartOutcome> = state.results.clone();
        let mut succeeded = 0usize;
        for shell in selected {
            let targets = self.working.targets(shell).to_vec();
            let outcome = match self.service.plan_launch(shell, &targets) {
                Ok(plan) => match self.service.launch(&plan) {
                    Ok(receipt) => {
                        let _ = self.service.clear_pending_restart(shell);
                        succeeded += 1;
                        RestartOutcome::Success(format!(
                            "Opened a new {} window ({})",
                            shell.display_name(),
                            receipt.display_command
                        ))
                    }
                    Err(e) => RestartOutcome::Failure {
                        message: e.to_string(),
                        hint: self.reload_command_for(shell),
                    },
                },
                Err(RestartError::ShellNotInstalled { .. }) => RestartOutcome::Failure {
                    message: format!(
                        "{} is not installed, so a new session can't be opened right now.",
                        shell.display_name()
                    ),
                    hint: self.reload_command_for(shell),
                },
                Err(e) => RestartOutcome::Failure {
                    message: e.to_string(),
                    hint: self.reload_command_for(shell),
                },
            };
            results.insert(shell, outcome);
        }
        self.pending_restarts = self.service.pending_restarts();
        if let Some(r) = self.restart.as_mut() {
            r.attempted = true;
            r.results = results;
        }
        let pending_left = self.pending_restarts.len();
        let flash = if succeeded > 0 {
            Flash::success(format!(
                "Opened {succeeded} new terminal session(s).{}",
                if pending_left > 0 {
                    format!(" {pending_left} shell(s) still waiting for a restart.")
                } else {
                    String::new()
                }
            ))
        } else {
            Flash::warning(format!(
                "No new terminal was opened.{}{}",
                if pending_left > 0 {
                    " Restart reminders are still pending."
                } else {
                    ""
                },
                ""
            ))
        };
        self.flash = Some(flash.clone());
        push_toast(
            window,
            cx,
            if succeeded > 0 {
                ToastKind::Success
            } else {
                ToastKind::Warning
            },
            if succeeded > 0 {
                "Restart requested"
            } else {
                "Restart failed"
            },
            &flash.text,
        );
        cx.notify();
    }

    pub(crate) fn restart_later_or_close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let was_apply_prompt = self
            .restart
            .as_ref()
            .map(|r| r.from_apply && !r.attempted)
            .unwrap_or(false);
        self.overlay = Overlay::None;
        self.restart = None;
        if was_apply_prompt {
            let pending = self.pending_restarts.len();
            // An inline flash keeps the header and pending banner clickable; a toast in the
            // top-right corner would briefly cover the header's Restart pending button.
            self.set_flash(Flash::info(format!(
                "No problem. {pending} shell(s) kept as Restart pending — use the header or banner when you're ready, or open a new terminal yourself."
            )));
        } else {
            self.flash = None;
        }
        cx.notify();
    }

    pub(crate) fn dismiss_pending(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        if let Err(e) = self.service.clear_pending_restart(shell) {
            self.set_flash(Flash::error(format!(
                "Could not clear restart reminder: {e}"
            )));
        } else {
            self.pending_restarts = self.service.pending_restarts();
            self.set_flash(Flash::info(format!(
                "Cleared the restart reminder for {}. If you already opened a new terminal, you're all set.",
                shell.display_name()
            )));
        }
        cx.notify();
    }

    pub(crate) fn copy_reload_command(&mut self, shell: ShellId, cx: &mut Context<Self>) {
        let command = self.reload_command_for(shell);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(command.clone()));
        self.set_flash(Flash::info(format!(
            "Copied reload command for {}: {}",
            shell.display_name(),
            command.split(" — ").next().unwrap_or(command.as_str())
        )));
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Import
    // ------------------------------------------------------------------

    pub(crate) fn open_import(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.active_shell() else {
            self.set_flash(Flash::warning("Set up a shell before importing variables."));
            cx.notify();
            return;
        };
        let report = self.service.scan_imports(shell, &self.working);
        let selected: BTreeSet<usize> = report
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.value.is_some() && e.kind == environ_core::DetectedKind::Literal)
            .map(|(i, _)| i)
            .collect();
        self.import_shell = Some(shell);
        self.import = Some(ImportState {
            report,
            selected,
            warning: None,
        });
        self.overlay = Overlay::Import;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn toggle_import_entry(
        &mut self,
        idx: usize,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(imp) = self.import.as_mut() {
            if checked {
                imp.selected.insert(idx);
            } else {
                imp.selected.remove(&idx);
            }
        }
        cx.notify();
    }

    pub(crate) fn confirm_import(&mut self, cx: &mut Context<Self>) {
        let Some(imp) = self.import.take() else {
            return;
        };
        let Some(shell) = self.import_shell.take() else {
            self.overlay = Overlay::None;
            cx.notify();
            return;
        };
        let mut added = 0usize;
        let mut skipped = 0usize;
        let mut seen_specific: BTreeSet<String> = self
            .working
            .variables
            .iter()
            .filter(|v| matches!(&v.scope, Scope::Shells { shells } if shells.contains(&shell)))
            .map(|v| v.name.clone())
            .collect();

        for (idx, entry) in imp.report.entries.into_iter().enumerate() {
            if !imp.selected.contains(&idx) {
                continue;
            }
            let Some(value) = entry.value else {
                skipped += 1;
                continue;
            };
            if seen_specific.contains(&entry.name) {
                skipped += 1;
                continue;
            }
            let mut var = Variable::new(entry.name.clone(), entry.operation, value);
            var.scope = Scope::Shells {
                shells: BTreeSet::from([shell]),
            };
            var.secret = looks_secret(&entry.name);
            var.description = format!("Imported from {}:{}", entry.file.display(), entry.line);
            seen_specific.insert(entry.name);
            self.working.variables.push(var);
            added += 1;
        }

        self.overlay = Overlay::None;
        self.flash = Some(if added > 0 {
            Flash::success(format!(
                "Imported {added} variable(s) into the draft for {}.{} Review & apply to write files.",
                shell.display_name(),
                if skipped > 0 {
                    format!(" {skipped} skipped (dynamic or already defined for this shell).")
                } else {
                    String::new()
                }
            ))
        } else {
            Flash::warning(
                "No variables were imported. Dynamic expressions must be copied manually.",
            )
        });
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Views: history, settings, about
    // ------------------------------------------------------------------

    pub(crate) fn show_workspace(&mut self, cx: &mut Context<Self>) {
        self.view = MainView::Workspace;
        self.overlay = Overlay::None;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn show_history(&mut self, cx: &mut Context<Self>) {
        self.view = MainView::History;
        self.overlay = Overlay::None;
        self.flash = None;
        match self.service.history() {
            Ok(h) => self.history = h,
            Err(e) => self.set_flash(Flash::error(format!("Could not load history: {e}"))),
        }
        cx.notify();
    }

    pub(crate) fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.view = MainView::Settings;
        self.overlay = Overlay::None;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn show_about(&mut self, cx: &mut Context<Self>) {
        self.view = MainView::About;
        self.overlay = Overlay::None;
        self.flash = None;
        cx.notify();
    }

    pub(crate) fn restore_transaction(&mut self, txn_id: &str, cx: &mut Context<Self>) {
        match self.service.build_restore_plan(txn_id) {
            Ok(plan) => {
                if !plan.can_apply() {
                    self.set_flash(Flash::info(
                        "The current configuration already matches that backup.",
                    ));
                } else {
                    self.preview = Some(PreviewState {
                        plan,
                        reveal_secrets: false,
                        error: None,
                        conflict_files: Vec::new(),
                        applying: false,
                    });
                    self.overlay = Overlay::Preview;
                    self.flash = Some(Flash::info(
                        "Review the restore diff, then apply it as a new transaction.",
                    ));
                }
            }
            Err(e) => self.set_flash(Flash::error(format!("Could not prepare restore: {e}"))),
        }
        cx.notify();
    }

    pub(crate) fn set_theme(
        &mut self,
        theme: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.theme = theme;
        let _ = self.service.save_settings(&self.settings);
        self.apply_theme(window, cx);
        cx.notify();
    }

    pub(crate) fn save_setting_toggle(
        &mut self,
        which: &'static str,
        value: bool,
        cx: &mut Context<Self>,
    ) {
        match which {
            "prompt_restart" => self.settings.prompt_restart = value,
            "review_before_apply" => self.settings.review_before_apply = value,
            "mask_secrets" => self.settings.mask_secrets = value,
            "confirm_delete" => self.settings.confirm_delete = value,
            _ => {}
        }
        if let Err(e) = self.service.save_settings(&self.settings) {
            self.set_flash(Flash::error(format!("Could not save settings: {e}")));
        }
        cx.notify();
    }

    pub(crate) fn set_backup_retention(&mut self, value: usize, cx: &mut Context<Self>) {
        self.settings.backup_retention = value.clamp(5, 100);
        if let Err(e) = self.service.save_settings(&self.settings) {
            self.set_flash(Flash::error(format!("Could not save settings: {e}")));
        }
        cx.notify();
    }

    pub(crate) fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        cx.notify();
    }

    pub(crate) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.search_query.clear();
        cx.notify();
    }
}

// ---------------------------------------------------------------------------
// Small helpers shared with view.rs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) enum ToastKind {
    Success,
    Warning,
}

pub(crate) fn push_toast(
    window: &mut Window,
    cx: &mut Context<EnvironApp>,
    kind: ToastKind,
    title: &str,
    message: &str,
) {
    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::notification::Notification;
    let notification = match kind {
        ToastKind::Success => Notification::success(message.to_string()),
        ToastKind::Warning => Notification::warning(message.to_string()),
    }
    .title(title.to_string());
    window.push_notification(notification, cx);
}

/// Formats a plan summary for history rows.
pub(crate) fn history_summary(summary: &PlanSummary, shells: &[ShellId]) -> String {
    summary_text(summary, shells)
}
