//! Headless GPUI integration tests for the production Environ view.
//!
//! Run with: `cargo test -p environ-app --features test-support ui_tests`

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use environ_core::{
    LaunchPlan, LaunchReceipt, LauncherStatus, RestartError, ShellId, ShellRestarter,
};
use environ_services::{AppPaths, WorkspaceService};
use environ_shells::adapter;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, WindowBounds, WindowOptions, px, size,
};

use crate::app::EnvironApp;
use crate::state::{Overlay, RestartOutcome};

#[derive(Default)]
struct FakeRestarter {
    launched: Mutex<Vec<ShellId>>,
    fail: Mutex<Option<ShellId>>,
}

impl FakeRestarter {
    fn new(fail: Option<ShellId>) -> Self {
        Self {
            launched: Mutex::new(Vec::new()),
            fail: Mutex::new(fail),
        }
    }
}

impl ShellRestarter for FakeRestarter {
    fn launcher_status(&self) -> LauncherStatus {
        LauncherStatus {
            xdg_terminal_exec: Some(PathBuf::from("/usr/bin/xdg-terminal-exec")),
            terminals: vec!["xterm".to_string()],
        }
    }

    fn plan_launch(&self, shell: ShellId, targets: &[PathBuf]) -> Result<LaunchPlan, RestartError> {
        let args = adapter(shell).fresh_session_args(targets);
        let mut terminal_args: Vec<OsString> = vec![OsString::from("--")];
        terminal_args.push(OsString::from(format!("/usr/bin/{}", shell.as_str())));
        terminal_args.extend(args.iter().cloned());
        Ok(LaunchPlan {
            shell,
            shell_binary: PathBuf::from(format!("/usr/bin/{}", shell.as_str())),
            shell_args: args,
            terminal_program: PathBuf::from("/usr/bin/xdg-terminal-exec"),
            terminal_args,
            display_command: format!("/usr/bin/{}", shell.as_str()),
        })
    }

    fn launch(&self, plan: &LaunchPlan) -> Result<LaunchReceipt, RestartError> {
        if *self.fail.lock().unwrap() == Some(plan.shell) {
            return Err(RestartError::NoTerminal);
        }
        self.launched.lock().unwrap().push(plan.shell);
        Ok(LaunchReceipt {
            shell: plan.shell,
            display_command: plan.display_command.clone(),
        })
    }
}

struct TestHarness {
    tmp: tempfile::TempDir,
    paths: AppPaths,
    restarter: Arc<FakeRestarter>,
    app: Entity<EnvironApp>,
    window: AnyWindowHandle,
}

async fn open_app(
    cx: &mut TestAppContext,
    setup: impl FnOnce(&Path),
    fail_shell: Option<ShellId>,
) -> TestHarness {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path());
    let paths = AppPaths::for_test_home(tmp.path());
    let restarter = Arc::new(FakeRestarter::new(fail_shell));
    let service = WorkspaceService::with_restarter(paths.clone(), restarter.clone());
    cx.update(gpui_kit::init);

    let service_in = service.clone();
    let open = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds::new(
                    Default::default(),
                    size(px(1280.), px(860.)),
                ))),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let service = service_in.clone();
                cx.new(|cx| EnvironApp::new(service, window, cx))
            },
        )
    });
    let (window, app) = open.await.expect("open test window");
    TestHarness {
        tmp,
        paths,
        restarter,
        app,
        window,
    }
}

/// Drives the real UI: onboarding → add EDITOR=nvim → review & apply. Leaves the app on
/// the restart prompt.
fn add_editor_and_apply(h: &TestHarness, cx: &mut TestAppContext) {
    let app = h.app.clone();
    let window_handle = h.window;
    cx.update_window(window_handle, |_, window, cx| {
        window.render_frame(cx);
        // Onboarding: Bash is first in the detection list.
        window.click(("onboarding-setup", 0usize), cx);
        assert_eq!(
            app.read(cx).overlay,
            Overlay::None,
            "onboarding should add the shell draft"
        );
        assert!(app.read(cx).working.is_enabled(ShellId::Bash));

        // Add variable through the editor overlay.
        window.click("toolbar-add", cx);
        assert_eq!(app.read(cx).overlay, Overlay::Editor);
        window.click("editor-name", cx);
        window.input("EDITOR", cx);
        window.click("editor-value", cx);
        window.input("nvim", cx);
        window.click("editor-save", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
        assert_eq!(app.read(cx).working.variables.len(), 1);
        assert_eq!(app.read(cx).working.variables[0].name, "EDITOR");

        // Review and apply.
        window.click("header-review-apply", cx);
        assert_eq!(app.read(cx).overlay, Overlay::Preview);
        window.click("preview-apply", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn apply_then_restart_now_opens_session_and_clears_pending(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "# my bashrc\nexport KEEP=1\n").unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();
    add_editor_and_apply(&h, cx);

    cx.update_window(h.window, |_, window, cx| {
        // After apply, the restart prompt is shown and the shell is recorded as pending.
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Restart);
            let prompt = state.restart.clone().expect("restart prompt");
            assert_eq!(prompt.shells, vec![ShellId::Bash]);
            assert!(prompt.selected.contains(&ShellId::Bash));
            assert!(prompt.from_apply);
            assert_eq!(state.pending_restarts.len(), 1);
            assert_eq!(state.pending_restarts[0].shell, ShellId::Bash);
            assert_eq!(state.baseline.variables[0].name, "EDITOR");
        }

        // Files on disk were updated.
        let bashrc = std::fs::read_to_string(h.tmp.path().join(".bashrc")).unwrap();
        assert!(bashrc.starts_with("# my bashrc\nexport KEEP=1\n"));
        assert!(bashrc.contains("# >>> environ:managed-loader v1 >>>"));
        let generated = std::fs::read_to_string(h.paths.generated_path(ShellId::Bash)).unwrap();
        assert!(generated.contains("export EDITOR='nvim'"));
        assert!(h.paths.state_file.exists());

        // Restart now: fake launcher records Bash, pending clears, Done appears.
        window.click("restart-now", cx);
        assert_eq!(*h.restarter.launched.lock().unwrap(), vec![ShellId::Bash]);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Restart);
            assert!(state.pending_restarts.is_empty());
            let prompt = state.restart.clone().unwrap();
            assert!(prompt.attempted);
            assert!(matches!(
                prompt.results.get(&ShellId::Bash),
                Some(RestartOutcome::Success(_))
            ));
        }
        window.click("restart-done", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
        assert!(app.read(cx).pending_restarts.is_empty());
        assert_eq!(app.read(cx).pending_count(), 0);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn restart_later_keeps_pending_and_banner_can_restart_it_later(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "").unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();
    add_editor_and_apply(&h, cx);

    cx.update_window(h.window, |_, window, cx| {
        assert_eq!(app.read(cx).overlay, Overlay::Restart);
        // Restart later: no launch, prompt closes, pending stays persisted.
        window.click("restart-later", cx);
        assert!(h.restarter.launched.lock().unwrap().is_empty());
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::None);
            assert_eq!(state.pending_restarts.len(), 1);
            assert!(state.pending_restart_for(ShellId::Bash));
        }
        assert!(h.paths.pending_restarts_file.exists());
        assert!(
            h.paths
                .pending_restarts_file
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777
                == 0o600
        );

        // Re-render so the overlay backdrop is gone and the new header button is hittable.
        window.render_frame(cx);
        // Reopen from the header button, then restart now.
        window.click("header-restart-pending", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Restart);
            assert!(!state.restart.as_ref().unwrap().from_apply);
        }
        window.click("restart-now", cx);
        assert_eq!(*h.restarter.launched.lock().unwrap(), vec![ShellId::Bash]);
        assert!(app.read(cx).pending_restarts.is_empty());
        window.click("restart-done", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
        // The pending store is removed when the last shell is cleared.
        assert!(!h.paths.pending_restarts_file.exists());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn restart_failure_keeps_pending_and_shows_recovery_hint(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "").unwrap();
        },
        Some(ShellId::Bash),
    )
    .await;
    let app = h.app.clone();
    add_editor_and_apply(&h, cx);

    cx.update_window(h.window, |_, window, cx| {
        window.click("restart-now", cx);
        assert!(h.restarter.launched.lock().unwrap().is_empty());
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Restart);
            assert!(state.restart.as_ref().unwrap().attempted);
            assert!(matches!(
                state.restart.as_ref().unwrap().results.get(&ShellId::Bash),
                Some(RestartOutcome::Failure { .. })
            ));
            assert_eq!(
                state.pending_restarts.len(),
                1,
                "failed shell must stay pending"
            );
        }
        // Closing after a failed attempt leaves the pending flag intact.
        window.click("restart-later", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
        assert_eq!(app.read(cx).pending_restarts.len(), 1);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn invalid_variable_name_blocks_save_and_stays_in_editor(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "").unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();

    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(("onboarding-setup", 0usize), cx);
        window.click("toolbar-add", cx);
        window.click("editor-name", cx);
        window.input("BAD-NAME", cx);
        window.click("editor-value", cx);
        window.input("x", cx);
        window.click("editor-save", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Editor, "invalid name must not save");
            assert!(state.working.variables.is_empty());
            assert!(state.editor.as_ref().unwrap().error.is_some());
        }
        window.click("editor-cancel", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn import_dialog_adds_literal_entries_and_skips_dynamic_ones(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(
                home.join(".bashrc"),
                "export IMPORTED='from file'\nexport DYNAMIC=$(some-command)\n",
            )
            .unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();

    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(("onboarding-setup", 0usize), cx);
        window.click("toolbar-import", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Import);
            let import = state.import.as_ref().unwrap();
            assert_eq!(import.report.entries.len(), 2);
            assert_eq!(import.selected.len(), 1, "only the literal entry is preselected");
            assert_eq!(import.report.entries[0].name, "IMPORTED");
            assert_eq!(import.report.entries[1].name, "DYNAMIC");
            assert!(import.report.entries[1].value.is_none());
        }
        window.click("import-confirm", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::None);
            assert_eq!(state.working.variables.len(), 1);
            let var = &state.working.variables[0];
            assert_eq!(var.name, "IMPORTED");
            assert_eq!(var.value, "from file");
            assert!(matches!(&var.scope, environ_core::Scope::Shells { shells } if shells.contains(&ShellId::Bash)));
            assert!(state.is_dirty());
        }
        // Original file untouched until an explicit apply.
        let content = std::fs::read_to_string(h.tmp.path().join(".bashrc")).unwrap();
        assert_eq!(content, "export IMPORTED='from file'\nexport DYNAMIC=$(some-command)\n");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn override_can_be_created_and_deleted_with_confirmation(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "").unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();

    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(("onboarding-setup", 0usize), cx);
        window.click("toolbar-add", cx);
        window.click("editor-name", cx);
        window.input("EDITOR", cx);
        window.click("editor-value", cx);
        window.input("nvim", cx);
        window.click("editor-save", cx);
        assert_eq!(app.read(cx).working.variables.len(), 1);

        // Create a shell-specific override from the shared row's Override button.
        window.click(("row-override", 0usize), cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::Editor);
            let editor = state.editor.as_ref().unwrap();
            assert!(editor.is_override);
            assert!(!editor.scope_all);
            assert!(editor.scope_shells.contains(&ShellId::Bash));
        }
        window.click("editor-value", cx);
        window.press("secondary-a", cx);
        window.input("hx", cx);
        window.click("editor-save", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::None);
            assert_eq!(state.working.variables.len(), 2);
            let specific = state
                .working
                .variables
                .iter()
                .find(|v| matches!(v.scope, environ_core::Scope::Shells { .. }))
                .expect("override variable");
            assert_eq!(specific.name, "EDITOR");
            assert_eq!(specific.value, "hx");
        }

        // The specific row sorts first; open it with its accessible Edit button and delete
        // through the confirmation.
        window.click(("row-edit", 0usize), cx);
        assert_eq!(app.read(cx).overlay, Overlay::Editor);
        window.click("editor-delete", cx);
        assert_eq!(app.read(cx).overlay, Overlay::ConfirmDelete);
        window.click("delete-cancel", cx);
        assert_eq!(
            app.read(cx).overlay,
            Overlay::Editor,
            "cancel returns to the editor"
        );
        window.click("editor-delete", cx);
        window.click("delete-confirm", cx);
        {
            let state = app.read(cx);
            assert_eq!(state.overlay, Overlay::None);
            assert_eq!(state.working.variables.len(), 1);
            assert!(state.working.variables[0].scope.is_all());
            assert_eq!(state.working.variables[0].value, "nvim");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn startup_targets_can_be_toggled_and_disable_shell(cx: &mut TestAppContext) {
    let h = open_app(
        cx,
        |home| {
            std::fs::write(home.join(".bashrc"), "").unwrap();
            std::fs::write(home.join(".profile"), "").unwrap();
        },
        None,
    )
    .await;
    let app = h.app.clone();

    cx.update_window(h.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(("onboarding-setup", 0usize), cx);
        // Open targets from the header, toggle .profile on, then verify draft state.
        window.click("header-edit-targets", cx);
        assert_eq!(app.read(cx).overlay, Overlay::Targets);
        window.click(("target-check", 1usize), cx);
        assert_eq!(app.read(cx).working.targets(ShellId::Bash).len(), 2);
        window.click(("target-check", 1usize), cx);
        assert_eq!(app.read(cx).working.targets(ShellId::Bash).len(), 1);
        window.click("targets-done", cx);
        assert_eq!(app.read(cx).overlay, Overlay::None);
    })
    .unwrap();
}
